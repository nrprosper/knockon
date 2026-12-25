use std::collections::HashMap;
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex, PoisonError};
use std::thread;

use knockon_engine::{Cancel, EngineError};
use knockon_impact::ImpactError;
use knockon_protocol::{ErrorKind, Failure, Query, RequestId, Response, ServerMessage};

use crate::answers::answer;
use crate::state::Shared;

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
            if let Err(error) = answer(&shared, query, &cancel, &respond) {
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

fn failure(error: &ImpactError) -> Failure {
    let kind = match error {
        ImpactError::Git(_) => ErrorKind::InvalidRequest,
        ImpactError::Engine(error) => kind(error),
    };
    Failure {
        error: kind,
        message: error.to_string(),
    }
}

fn kind(error: &EngineError) -> ErrorKind {
    match error {
        EngineError::Cancelled => ErrorKind::Cancelled,
        EngineError::NotReady => ErrorKind::NotReady,
        EngineError::NotAllowed => ErrorKind::NotAllowed,
        EngineError::InvalidPosition(_) => ErrorKind::InvalidRequest,
        EngineError::Stopped | EngineError::Io(_) | EngineError::Reported(_) => ErrorKind::Engine,
    }
}
