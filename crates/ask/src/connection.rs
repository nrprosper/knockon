use std::cell::Cell;
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, Sender};

use knockon_client::{Client, ClientEvent, LaunchDaemon};
use knockon_protocol::{
    Applied, ClientMessage, Endpoint, ErrorKind, IndexState, Query, Response, ServerMessage,
};

use crate::AskError;

/// A connection for a few questions, one after the other. Dropping it cancels what still runs.
pub struct Connection {
    client: Client,
    events: Receiver<Event>,
    stopper: Stopper,
    last_id: u64,
    has_changed: Cell<bool>,
    on_change: Option<Box<dyn Fn() + Send>>,
    copy: Option<PathBuf>,
}

enum Event {
    Daemon(ClientEvent),
    Woken,
    Stopped,
}

/// Ends the waiting from another thread.
#[derive(Clone)]
pub struct Stopper(Sender<Event>);

impl Stopper {
    pub fn stop(&self) {
        let _ = self.0.send(Event::Stopped);
    }

    /// Ends [`Connection::wait_for_change`], as if something had changed.
    pub fn wake(&self) {
        let _ = self.0.send(Event::Woken);
    }
}

impl Connection {
    /// Returns at once. The daemon is started in the background when it isn't running.
    pub fn open(endpoint: Endpoint, name: &str, launch: LaunchDaemon) -> Self {
        let (sender, events) = mpsc::channel();
        let stopper = Stopper(sender.clone());
        let client = Client::start(endpoint, name, launch, move |event| {
            let _ = sender.send(Event::Daemon(event));
        });
        Self {
            client,
            events,
            stopper,
            last_id: 0,
            has_changed: Cell::new(false),
            on_change: None,
            copy: None,
        }
    }

    /// Asks the daemon of a project about a copy of it, which needs no second engine.
    pub fn about_copy(self, copy: PathBuf) -> Self {
        Self {
            copy: Some(copy),
            ..self
        }
    }

    /// Tells at once when files or Git's state change, also in the middle of a question.
    pub fn on_change(self, tell: impl Fn() + Send + 'static) -> Self {
        Self {
            on_change: Some(Box::new(tell)),
            ..self
        }
    }

    pub fn stopper(&self) -> Stopper {
        self.stopper.clone()
    }

    /// Waits until the project is read. `on_progress` hears how many of how many parts are done.
    pub fn wait_until_ready(&self, on_progress: &mut dyn FnMut(u32, u32)) -> Result<(), AskError> {
        loop {
            let ServerMessage::Index { state } = self.next()? else {
                continue;
            };
            match state {
                IndexState::Starting => on_progress(0, 0),
                IndexState::Indexing { done, total } => on_progress(done, total),
                IndexState::Ready { .. } => return Ok(()),
                IndexState::Failed { reason } => return Err(AskError::Failed(reason)),
            }
        }
    }

    /// Waits until files or Git's state change, also when that was during the last question.
    pub fn wait_for_change(&self) -> Result<(), AskError> {
        while !self.has_changed.take() {
            self.hear()?;
        }
        Ok(())
    }

    /// Hands over every part of the answer.
    pub(crate) fn ask(
        &mut self,
        query: Query,
        on_part: &mut dyn FnMut(Response),
    ) -> Result<(), AskError> {
        self.last_id += 1;
        let request = self.last_id;
        let query = match &self.copy {
            // The project's own edits have to be known first, because the copy is told by them.
            Some(copy) if query != Query::Sync => Query::InCopy {
                copy: copy.clone(),
                query: Box::new(query),
            },
            _ => query,
        };
        self.client
            .send(ClientMessage::Request { id: request, query });
        loop {
            let ServerMessage::Response { id, response } = self.next()? else {
                continue;
            };
            if id != request {
                continue;
            }
            let is_last = match &response {
                Response::Failed(failure) if failure.error == ErrorKind::NeedsOwnEngine => {
                    return Err(AskError::NeedsOwnEngine(failure.message.clone()));
                }
                Response::Failed(failure) => return Err(AskError::new(&*failure.message)),
                Response::Usages(page) => page.last,
                Response::Problems(page) => page.last,
                Response::Impact(page) => page.last,
                Response::Nest(page) => page.last,
                Response::Plan(_) => false,
                _ => true,
            };
            on_part(response);
            if is_last {
                return Ok(());
            }
        }
    }

    /// For questions with an answer in one part.
    pub(crate) fn ask_once<T>(
        &mut self,
        query: Query,
        pick: impl Fn(Response) -> Option<T>,
    ) -> Result<T, AskError> {
        let mut found = None;
        self.ask(query, &mut |response| found = pick(response))?;
        found.ok_or_else(|| AskError::new("the daemon gave an answer to another question"))
    }

    /// Writes a plan. Only for a person who has seen it and said yes.
    pub fn apply(&mut self, plan: u64) -> Result<Applied, AskError> {
        self.ask_once(Query::Apply { plan }, |response| match response {
            Response::Applied(applied) => Some(applied),
            _ => None,
        })
    }

    fn next(&self) -> Result<ServerMessage, AskError> {
        loop {
            if let Some(message) = self.hear()? {
                return Ok(message);
            }
        }
    }

    /// Waits for one event, and gives what the daemon said if it was that.
    fn hear(&self) -> Result<Option<ServerMessage>, AskError> {
        match self.events.recv() {
            Ok(Event::Daemon(ClientEvent::Message(message))) => {
                if message == ServerMessage::WorkspaceChanged {
                    self.has_changed.set(true);
                    self.on_change.iter().for_each(|tell| tell());
                }
                Ok(Some(message))
            }
            Ok(Event::Daemon(ClientEvent::Connected { .. })) => Ok(None),
            Ok(Event::Daemon(ClientEvent::Disconnected { reason })) => {
                Err(AskError::Failed(reason))
            }
            Ok(Event::Woken) => {
                self.has_changed.set(true);
                Ok(None)
            }
            Ok(Event::Stopped) | Err(_) => Err(AskError::Stopped),
        }
    }
}
