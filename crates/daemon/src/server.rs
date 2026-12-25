use std::io;
use std::path::PathBuf;
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use knockon_engine::{CodeEngine, EngineError, OnProgress};
use knockon_protocol::{Endpoint, IndexState};

use crate::lifecycle::{Claim, is_same_user};
use crate::session;
use crate::state::Shared;
use crate::watcher::{self, ProjectWatcher};

const TICK: Duration = Duration::from_millis(5);

pub struct Options {
    pub root: PathBuf,
    pub endpoint: Endpoint,
    pub idle_timeout: Duration,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Exit {
    AlreadyRunning,
    Idle,
    Requested,
}

/// Serves until the daemon is idle for too long or a client asks it to stop.
pub fn serve<S>(options: Options, start_engine: S) -> io::Result<Exit>
where
    S: FnOnce(OnProgress) -> Result<Arc<dyn CodeEngine>, EngineError> + Send + 'static,
{
    let Some(claim) = Claim::acquire(&options.endpoint)? else {
        return Ok(Exit::AlreadyRunning);
    };
    claim.listener.set_nonblocking(true)?;
    let shared = Arc::new(Shared::new());
    start_indexing(&shared, options.root.clone(), start_engine);

    loop {
        match claim.listener.accept() {
            Ok((stream, _)) if is_same_user(&stream) => {
                stream.set_nonblocking(false)?;
                session::start(stream, Arc::clone(&shared), options.root.clone());
            }
            Ok(_) => {}
            Err(error) if error.kind() == io::ErrorKind::WouldBlock => thread::sleep(TICK),
            Err(error) => return Err(error),
        }
        if shared.is_stopping() {
            shared.disconnect_all();
            return Ok(Exit::Requested);
        }
        if shared
            .idle_since()
            .is_some_and(|since| idle_for(since) >= options.idle_timeout)
        {
            return Ok(Exit::Idle);
        }
    }
}

fn idle_for(since: Instant) -> Duration {
    Instant::now().saturating_duration_since(since)
}

fn start_indexing<S>(shared: &Arc<Shared>, root: PathBuf, start_engine: S)
where
    S: FnOnce(OnProgress) -> Result<Arc<dyn CodeEngine>, EngineError> + Send + 'static,
{
    let shared = Arc::clone(shared);
    thread::spawn(move || {
        let started = Instant::now();
        let progress = Arc::clone(&shared);
        let on_progress: OnProgress =
            Box::new(move |done, total| progress.set_index(IndexState::Indexing { done, total }));
        // Watching starts first, so an edit made during indexing isn't missed.
        let watcher = ProjectWatcher::start(&root);
        match start_engine(on_progress) {
            Ok(engine) => {
                let files = engine.file_count();
                shared.set_engine(Arc::clone(&engine));
                let millis = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
                match watcher {
                    Ok(watcher) => watcher::watch(watcher, &engine),
                    Err(error) => eprintln!("changes won't be noticed: {error}"),
                }
                shared.set_index(IndexState::Ready { files, millis });
            }
            Err(error) => shared.set_index(IndexState::Failed {
                reason: error.to_string(),
            }),
        }
    });
}
