use std::io;
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{self, Receiver};
use std::thread;
use std::time::{Duration, Instant};

use knockon_client::{Client, ClientEvent};
use knockon_protocol::{ClientMessage, Endpoint, IndexState, Query, Response, ServerMessage};

use crate::interface::Runtime;
use crate::report::Report;
use crate::{binary, memory};

const TIMEOUT: Duration = Duration::from_secs(300);

/// A daemon that has loaded the project, and a connection to it.
pub struct RunningDaemon {
    pub connection: Connection,
    process: Child,
    _runtime: Runtime,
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
            _runtime: runtime,
        })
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

    pub fn ask(&mut self, query: Query) -> io::Result<Answer> {
        self.next_id += 1;
        let id = self.next_id;
        let asked = Instant::now();
        self.client.send(ClientMessage::Request { id, query });
        let (mut first, mut responses) = (None, Vec::new());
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
            let is_last = match &response {
                Response::Failed(failure) => {
                    return Err(io::Error::other(failure.message.clone()));
                }
                Response::Usages(page) => page.last,
                Response::Problems(page) => page.last,
                _ => true,
            };
            responses.push(response);
            if is_last {
                let complete = asked.elapsed();
                return Ok(Answer {
                    first,
                    complete,
                    responses,
                });
            }
        }
    }
}
