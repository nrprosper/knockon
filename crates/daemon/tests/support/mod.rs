use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::mpsc::{self, Receiver};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use knockon_client::{Client, ClientEvent};
use knockon_daemon::{Exit, Options, serve};
use knockon_engine::{Cancel, CodeEngine, EngineError, FileChange, Position};
use knockon_protocol::{Endpoint, IndexState, Location, Response, ServerMessage};

pub const WAIT: Duration = Duration::from_secs(5);

#[derive(Default)]
pub struct FakeEngine {
    pub usages: u32,
    pub waits_for_cancel: bool,
    pub changes: Arc<Mutex<Vec<FileChange>>>,
}

impl CodeEngine for FakeEngine {
    fn file_count(&self) -> u32 {
        7
    }

    fn usages(&self, position: &Position, cancel: &Cancel) -> Result<Vec<Location>, EngineError> {
        if self.waits_for_cancel && position.line == 1 {
            while !cancel.is_cancelled() {
                thread::sleep(Duration::from_millis(1));
            }
            return Err(EngineError::Cancelled);
        }
        let place = |line| Location {
            file: position.file.clone(),
            line,
            column: 1,
        };
        Ok((1..=self.usages).map(place).collect())
    }

    fn files_changed(&self, changes: &[FileChange]) -> Result<(), EngineError> {
        self.changes.lock().unwrap().extend_from_slice(changes);
        Ok(())
    }
}

pub struct Project {
    pub root: PathBuf,
    pub endpoint: Endpoint,
}

impl Project {
    pub fn new() -> Self {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let name = format!(
            "knockon-test-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        );
        let base = std::env::temp_dir().join(name);
        let root = base.join("project");
        std::fs::create_dir_all(&root).unwrap();
        Self {
            endpoint: Endpoint::new(&base, &root),
            root,
        }
    }

    pub fn serve(&self, engine: FakeEngine, idle_timeout: Duration) -> JoinHandle<Exit> {
        let options = Options {
            root: self.root.clone(),
            endpoint: self.endpoint.clone(),
            idle_timeout,
        };
        thread::spawn(move || serve(options, move |_| Ok(Arc::new(engine) as _)).unwrap())
    }

    pub fn connect(&self) -> Connection {
        let (sender, events) = mpsc::channel();
        let client = Client::start(
            self.endpoint.clone(),
            "test",
            Box::new(|| Ok(())),
            move |event| drop(sender.send(event)),
        );
        Connection { client, events }
    }
}

impl Drop for Project {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(self.root.parent().unwrap());
    }
}

pub struct Connection {
    pub client: Client,
    pub events: Receiver<ClientEvent>,
}

impl Connection {
    pub fn wait_for<T>(&self, mut pick: impl FnMut(ClientEvent) -> Option<T>) -> T {
        loop {
            if let Some(found) = pick(self.events.recv_timeout(WAIT).unwrap()) {
                return found;
            }
        }
    }

    pub fn wait_until_ready(&self) {
        self.wait_for(|event| match event {
            ClientEvent::Message(ServerMessage::Index {
                state: IndexState::Ready { .. },
            }) => Some(()),
            _ => None,
        });
    }

    pub fn response(&self) -> (u64, Response) {
        self.wait_for(|event| match event {
            ClientEvent::Message(ServerMessage::Response { id, response }) => Some((id, response)),
            _ => None,
        })
    }
}
