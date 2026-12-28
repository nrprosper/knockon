use std::collections::HashMap;
use std::net::Shutdown;
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Instant;

use knockon_engine::CodeEngine;
use knockon_protocol::{IndexState, ProtocolVersion, ServerMessage};

use crate::edits::Edits;
use crate::refactors::Refactors;
use crate::trust::Trust;

type SessionId = u64;

/// Everything the sessions, the engine thread and the watcher share.
pub struct Shared {
    pub root: PathBuf,
    pub trust: Trust,
    pub refactors: Refactors,
    pub edits: Edits,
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

struct Session {
    version: ProtocolVersion,
    outgoing: Sender<ServerMessage>,
    stream: UnixStream,
}

impl Shared {
    pub fn new(root: PathBuf, trust: Trust, refactors: Refactors, edits: Edits) -> Self {
        Self {
            root,
            trust,
            refactors,
            edits,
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

    pub fn join(
        &self,
        version: ProtocolVersion,
        stream: UnixStream,
        outgoing: Sender<ServerMessage>,
    ) -> SessionId {
        let mut inner = self.lock();
        inner.next_session += 1;
        inner.idle_since = None;
        let id = inner.next_session;
        let _ = outgoing.send(ServerMessage::Index {
            state: inner.index.clone(),
        });
        let session = Session {
            version,
            outgoing,
            stream,
        };
        inner.sessions.insert(id, session);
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
        for session in inner.sessions.values() {
            let _ = session.outgoing.send(ServerMessage::Index {
                state: state.clone(),
            });
        }
        inner.index = state;
    }

    pub fn announce_change(&self) {
        // Version 1.0 disconnects when it hears something new.
        for session in self.lock().sessions.values() {
            if session.version.minor >= 1 {
                let _ = session.outgoing.send(ServerMessage::WorkspaceChanged);
            }
        }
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
