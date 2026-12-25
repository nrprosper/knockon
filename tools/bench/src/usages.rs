use std::io;
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::mpsc::{self, Receiver};
use std::thread;
use std::time::{Duration, Instant};

use knockon_client::{Client, ClientEvent};
use knockon_protocol::{ClientMessage, Endpoint, IndexState, Query, Response, ServerMessage};

use crate::interface::Runtime;
use crate::report::Report;
use crate::symbols::{self, Symbol};
use crate::{binary, memory};

const USAGES_MS: f64 = 200.0;
const INDEX_TIMEOUT: Duration = Duration::from_secs(300);
const SYMBOLS: usize = 8;
const ROUNDS: usize = 15;

pub fn measure(project: &Path, report: &mut Report) -> io::Result<()> {
    let groups = symbols::pick(project, SYMBOLS)?;
    let runtime = Runtime::new()?;
    let endpoint = Endpoint::new(&runtime.0, project);
    let started = Instant::now();
    let mut daemon = Command::new(binary()?)
        .arg("daemon")
        .arg(project)
        .env("XDG_RUNTIME_DIR", &runtime.0)
        .stdin(Stdio::null())
        .spawn()?;
    let mut connection = Connection::open(endpoint);
    let files = connection.wait_until_ready()?;
    report.time("Cold index", &[started.elapsed()], None);
    report.fact("Files", files);

    let (_, first, _) = connection.usages(&groups[0].1[0])?;
    report.time("First query after indexing", &[first], None);
    for (name, symbols) in &groups {
        let mut totals = Vec::new();
        for symbol in symbols {
            totals.push(connection.usages(symbol)?.2);
        }
        let (mut first_page, mut complete) = (Vec::new(), Vec::new());
        for _ in 0..ROUNDS {
            for (symbol, total) in symbols.iter().zip(&totals) {
                let (page, all, found) = connection.usages(symbol)?;
                if found != *total {
                    let place = format!("{}:{}", symbol.file.display(), symbol.line);
                    report.fail(format!("{place} had {total} usages, then {found}"));
                }
                first_page.push(page);
                complete.push(all);
            }
        }
        report.time(&format!("Usages, {name}, first page"), &first_page, None);
        report.time(
            &format!("Usages, {name}, complete"),
            &complete,
            Some(USAGES_MS),
        );
        report.fact(
            &format!("Most usages, {name}"),
            totals.iter().max().unwrap_or(&0),
        );
    }

    thread::sleep(Duration::from_secs(2));
    let memory = memory::of_tree(daemon.id())?;
    report.fact("Memory, settled", format!("{} MB", memory.settled_mb));
    report.fact("Memory, peak", format!("{} MB", memory.peak_mb));
    connection.client.send(ClientMessage::Shutdown);
    daemon.wait()?;
    Ok(())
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

struct Connection {
    client: Client,
    events: Receiver<ClientEvent>,
    next_id: u64,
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
                .recv_timeout(INDEX_TIMEOUT)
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
            match self.next()? {
                ServerMessage::Index {
                    state: IndexState::Ready { files, .. },
                } => return Ok(files),
                ServerMessage::Index {
                    state: IndexState::Failed { reason },
                } => {
                    return Err(io::Error::other(reason));
                }
                _ => {}
            }
        }
    }

    /// Returns the time to the first page, the time to the last one, and the number of usages.
    fn usages(&mut self, symbol: &Symbol) -> io::Result<(Duration, Duration, u32)> {
        self.next_id += 1;
        let query = Query::Usages {
            file: symbol.file.clone(),
            line: symbol.line,
            column: symbol.column,
        };
        let asked = Instant::now();
        self.client.send(ClientMessage::Request {
            id: self.next_id,
            query,
        });
        let mut first = None;
        loop {
            match self.next()? {
                ServerMessage::Response {
                    id,
                    response: Response::Usages(page),
                } if id == self.next_id => {
                    let first = *first.get_or_insert_with(|| asked.elapsed());
                    if page.last {
                        return Ok((first, asked.elapsed(), page.total));
                    }
                }
                ServerMessage::Response {
                    response: Response::Failed(failure),
                    ..
                } => {
                    return Err(io::Error::other(failure.message));
                }
                _ => {}
            }
        }
    }
}
