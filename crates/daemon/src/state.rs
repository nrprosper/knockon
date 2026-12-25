use std::collections::HashMap;
use std::net::Shutdown;
use std::os::unix::net::UnixStream;
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Instant;

use knockon_engine::CodeEngine;
use knockon_protocol::{IndexState, ServerMessage};

type SessionId = u64;

/// Everything the sessions, the engine thread and the watcher share.
pub struct Shared {
    inner: Mutex<Inner>,
}

struct Inner {
    index: IndexState,
    engine: Option<Arc<dyn CodeEngine>>,
    sessions: HashMap<SessionId, Session>,
    next_session: SessionId,
    idle_since: Option<Instant>,
    stopping: bool,
}

impl Inner {
    fn send_to_all(&self, message: &ServerMessage) {
        for session in self.sessions.values() {
            let _ = session.outgoing.send(message.clone());
        }
    }
}

struct Session {
    outgoing: Sender<ServerMessage>,
    stream: UnixStream,
}

impl Shared {
    pub fn new() -> Self {
        Self {
            inner: Mutex::new(Inner {
                index: IndexState::Starting,
                engine: None,
                sessions: HashMap::new(),
                next_session: 0,
                idle_since: Some(Instant::now()),
                stopping: false,
            }),
        }
    }

    pub fn join(&self, stream: UnixStream, outgoing: Sender<ServerMessage>) -> SessionId {
        let mut inner = self.lock();
        inner.next_session += 1;
        inner.idle_since = None;
        let id = inner.next_session;
        let _ = outgoing.send(ServerMessage::Index {
            state: inner.index.clone(),
        });
        inner.sessions.insert(id, Session { outgoing, stream });
        id
    }

    pub fn leave(&self, id: SessionId) {
        let mut inner = self.lock();
        inner.sessions.remove(&id);
        if inner.sessions.is_empty() {
            inner.idle_since = Some(Instant::now());
        }
    }

    pub fn set_index(&self, state: IndexState) {
        let mut inner = self.lock();
        inner.send_to_all(&ServerMessage::Index {
            state: state.clone(),
        });
        inner.index = state;
    }

    pub fn announce_change(&self) {
        self.lock().send_to_all(&ServerMessage::WorkspaceChanged);
    }

    pub fn set_engine(&self, engine: Arc<dyn CodeEngine>) {
        self.lock().engine = Some(engine);
    }

    pub fn engine(&self) -> Option<Arc<dyn CodeEngine>> {
        self.lock().engine.clone()
    }

    pub fn status(&self) -> (IndexState, usize) {
        let inner = self.lock();
        (inner.index.clone(), inner.sessions.len())
    }

    pub fn idle_since(&self) -> Option<Instant> {
        self.lock().idle_since
    }

    pub fn stop(&self) {
        self.lock().stopping = true;
    }

    pub fn is_stopping(&self) -> bool {
        self.lock().stopping
    }

    pub fn disconnect_all(&self) {
        for session in self.lock().sessions.values() {
            let _ = session.stream.shutdown(Shutdown::Both);
        }
    }

    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(PoisonError::into_inner)
    }
}
