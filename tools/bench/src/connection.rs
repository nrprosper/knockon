use std::io;
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{self, Receiver};
use std::thread;
use std::time::{Duration, Instant};

use knockon_client::{Client, ClientEvent};
use knockon_protocol::{
    ClientMessage, Endpoint, IndexState, Query, RequestId, Response, ServerMessage,
};

use crate::interface::Runtime;
use crate::report::Report;
use crate::{binary, memory};

const TIMEOUT: Duration = Duration::from_secs(300);

/// A daemon that has loaded the project, and a connection to it.
pub struct RunningDaemon {
    pub connection: Connection,
    process: Child,
    runtime: Runtime,
}

impl RunningDaemon {
    pub fn start(project: &Path, report: &mut Report) -> io::Result<Self> {
        let runtime = Runtime::new()?;
        let started = Instant::now();
        let process = Command::new(binary()?)
            .arg("daemon")
            .arg(project)
            .env("XDG_RUNTIME_DIR", &runtime.0)
            .env("XDG_STATE_HOME", runtime.0.join("state"))
            .stdin(Stdio::null())
            .spawn()?;
        let connection = Connection::open(Endpoint::new(&runtime.0, project));
        let files = connection.wait_until_ready()?;
        report.time("Cold index", &[started.elapsed()], None);
        report.fact("Files", files);
        Ok(Self {
            connection,
            process,
            runtime,
        })
    }

    /// A `knockon` that finds this daemon.
    pub fn command(&self) -> io::Result<Command> {
        let mut command = Command::new(binary()?);
        command
            .env("XDG_RUNTIME_DIR", &self.runtime.0)
            .env("XDG_STATE_HOME", self.runtime.0.join("state"));
        Ok(command)
    }

    pub fn stop(mut self, report: &mut Report) -> io::Result<()> {
        thread::sleep(Duration::from_secs(2));
        let memory = memory::of_tree(self.process.id())?;
        report.fact("Memory, settled", format!("{} MB", memory.settled_mb));
        report.fact("Memory, peak", format!("{} MB", memory.peak_mb));
        self.connection.client.send(ClientMessage::Shutdown);
        self.process.wait()?;
        Ok(())
    }
}

pub fn stop_daemon(endpoint: &Endpoint) -> io::Result<()> {
    let socket = endpoint.socket.clone();
    let connection = Connection::open(endpoint.clone());
    connection.client.send(ClientMessage::Shutdown);
    let deadline = Instant::now() + Duration::from_secs(10);
    while socket.exists() {
        if Instant::now() > deadline {
            return Err(io::Error::other("the daemon did not stop"));
        }
        thread::sleep(Duration::from_millis(1));
    }
    Ok(())
}

pub struct Connection {
    client: Client,
    events: Receiver<ClientEvent>,
    next_id: u64,
}

pub struct Answer {
    /// The time until the first part arrived, and until everything did.
    pub first: Duration,
    pub complete: Duration,
    /// When the last type error arrived, if there was one.
    pub last_error: Option<Duration>,
    pub responses: Vec<Response>,
}

impl Connection {
    fn open(endpoint: Endpoint) -> Self {
        let (sender, events) = mpsc::channel();
        let client = Client::start(endpoint, "bench", Box::new(|| Ok(())), move |event| {
            drop(sender.send(event))
        });
        Self {
            client,
            events,
            next_id: 0,
        }
    }

    fn next(&self) -> io::Result<ServerMessage> {
        loop {
            match self
                .events
                .recv_timeout(TIMEOUT)
                .map_err(io::Error::other)?
            {
                ClientEvent::Message(message) => return Ok(message),
                ClientEvent::Connected { .. } => {}
                ClientEvent::Disconnected { reason } => return Err(io::Error::other(reason)),
            }
        }
    }

    fn wait_until_ready(&self) -> io::Result<u32> {
        loop {
            let ServerMessage::Index { state } = self.next()? else {
                continue;
            };
            match state {
                IndexState::Ready { files, .. } => return Ok(files),
                IndexState::Failed { reason } => return Err(io::Error::other(reason)),
                _ => {}
            }
        }
    }

    /// Sends a query without waiting for the answer.
    pub fn start(&mut self, query: Query) -> RequestId {
        self.next_id += 1;
        let id = self.next_id;
        self.client.send(ClientMessage::Request { id, query });
        id
    }

    pub fn cancel(&self, id: RequestId) {
        self.client.send(ClientMessage::Cancel { id });
    }

    /// Waits until the daemon has seen an edit.
    pub fn wait_for_change(&self) -> io::Result<()> {
        while self.next()? != ServerMessage::WorkspaceChanged {}
        Ok(())
    }

    pub fn ask(&mut self, query: Query) -> io::Result<Answer> {
        let asked = Instant::now();
        let id = self.start(query);
        let (mut first, mut last_error, mut responses) = (None, None, Vec::new());
        loop {
            let ServerMessage::Response {
                id: answered,
                response,
            } = self.next()?
            else {
                continue;
            };
            if answered != id {
                continue;
            }
            let first = *first.get_or_insert_with(|| asked.elapsed());
            if matches!(&response, Response::Impact(page) if !page.problems.is_empty()) {
                last_error = Some(asked.elapsed());
            }
            let is_last = match &response {
                Response::Failed(failure) => {
                    return Err(io::Error::other(failure.message.clone()));
                }
                Response::Usages(page) => page.last,
                Response::Problems(page) => page.last,
                Response::Impact(page) => page.last,
                Response::Nest(page) => page.last,
                Response::Plan(_) => false,
                _ => true,
            };
            responses.push(response);
            if is_last {
                let complete = asked.elapsed();
                return Ok(Answer {
                    first,
                    complete,
                    last_error,
                    responses,
                });
            }
        }
    }
}
