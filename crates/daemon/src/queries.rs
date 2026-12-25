use std::collections::HashMap;
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex, PoisonError};
use std::thread;

use knockon_engine::{Cancel, EngineError, Position};
use knockon_protocol::{ErrorKind, Failure, Query, RequestId, Response, ServerMessage, UsagesPage};

use crate::state::Shared;

const PAGE_SIZE: usize = 200;

/// The running queries of one client.
pub struct Queries {
    shared: Arc<Shared>,
    outgoing: Sender<ServerMessage>,
    running: Arc<Mutex<HashMap<RequestId, Cancel>>>,
}

impl Queries {
    pub fn new(shared: Arc<Shared>, outgoing: Sender<ServerMessage>) -> Self {
        Self {
            shared,
            outgoing,
            running: Arc::default(),
        }
    }

    pub fn start(&self, id: RequestId, query: Query) {
        let cancel = Cancel::default();
        self.with_running(|running| running.insert(id, cancel.clone()));
        let (shared, outgoing, running) = (
            Arc::clone(&self.shared),
            self.outgoing.clone(),
            Arc::clone(&self.running),
        );
        thread::spawn(move || {
            let respond = |response| {
                let _ = outgoing.send(ServerMessage::Response { id, response });
            };
            if let Err(error) = run(&shared, query, &cancel, &respond) {
                respond(Response::Failed(failure(&error)));
            }
            running
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .remove(&id);
        });
    }

    pub fn cancel(&self, id: RequestId) {
        self.with_running(|running| running.get(&id).map(Cancel::cancel));
    }

    pub fn cancel_all(&self) {
        self.with_running(|running| running.values().for_each(Cancel::cancel));
    }

    fn with_running<T>(&self, action: impl FnOnce(&mut HashMap<RequestId, Cancel>) -> T) -> T {
        action(&mut self.running.lock().unwrap_or_else(PoisonError::into_inner))
    }
}

fn run(
    shared: &Shared,
    query: Query,
    cancel: &Cancel,
    respond: &impl Fn(Response),
) -> Result<(), EngineError> {
    match query {
        Query::Status => {
            let (index, clients) = shared.status();
            respond(Response::Status {
                index,
                clients: u32::try_from(clients).unwrap_or(u32::MAX),
            });
        }
        Query::Usages { file, line, column } => {
            let engine = shared.engine().ok_or(EngineError::NotReady)?;
            let locations = engine.usages(&Position { file, line, column }, cancel)?;
            let total = u32::try_from(locations.len()).unwrap_or(u32::MAX);
            let mut pages = locations.chunks(PAGE_SIZE).peekable();
            if pages.peek().is_none() {
                respond(Response::Usages(UsagesPage {
                    locations: Vec::new(),
                    total,
                    last: true,
                }));
            }
            while let Some(page) = pages.next() {
                if cancel.is_cancelled() {
                    return Err(EngineError::Cancelled);
                }
                let last = pages.peek().is_none();
                respond(Response::Usages(UsagesPage {
                    locations: page.to_vec(),
                    total,
                    last,
                }));
            }
        }
    }
    Ok(())
}

fn failure(error: &EngineError) -> Failure {
    let kind = match error {
        EngineError::Cancelled => ErrorKind::Cancelled,
        EngineError::NotReady => ErrorKind::NotReady,
        EngineError::InvalidPosition(_) => ErrorKind::InvalidRequest,
        EngineError::Stopped | EngineError::Io(_) | EngineError::Reported(_) => ErrorKind::Engine,
    };
    Failure {
        error: kind,
        message: error.to_string(),
    }
}
