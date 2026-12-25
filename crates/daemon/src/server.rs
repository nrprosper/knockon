use std::io;
use std::path::PathBuf;
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use knockon_engine::{Cancel, CodeEngine, EngineError, OnProgress};
use knockon_protocol::{Endpoint, IndexState};

use crate::edits::Edits;
use crate::lifecycle::{Claim, is_same_user};
use crate::refactors::Refactors;
use crate::session;
use crate::state::Shared;
use crate::trust::Trust;
use crate::watcher::ProjectWatcher;

const TICK: Duration = Duration::from_millis(5);

pub struct Options {
    pub root: PathBuf,
    pub endpoint: Endpoint,
    pub idle_timeout: Duration,
    /// Where the user's answer about running the project's own TypeScript is kept.
    pub trust_file: PathBuf,
    /// Where the last refactorings are kept, so that they can be undone.
    pub history_file: PathBuf,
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
    let shared = Arc::new(Shared::new(
        options.root.clone(),
        Trust::new(options.trust_file.clone()),
        Refactors::new(options.history_file.clone()),
        Edits::new(edits_folder(&options.endpoint)),
    ));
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
            shared.refactors.finish();
            shared.edits.clear();
            shared.disconnect_all();
            return Ok(Exit::Requested);
        }
        if shared
            .idle_since()
            .is_some_and(|since| idle_for(since) >= options.idle_timeout)
        {
            shared.edits.clear();
            return Ok(Exit::Idle);
        }
    }
}

fn edits_folder(endpoint: &Endpoint) -> PathBuf {
    endpoint.directory.join(format!("{}.edits", endpoint.name))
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
        match ProjectWatcher::start(&root, &shared.edits) {
            Ok(watcher) => watcher.run_in_background(&shared),
            Err(error) => eprintln!("changes won't be noticed: {error}"),
        }
        match start_engine(on_progress) {
            Ok(engine) => {
                let files = engine.file_count();
                shared.set_engine(Arc::clone(&engine));
                let millis = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
                shared.set_index(IndexState::Ready { files, millis });
                // The first symbol search has to read every file, so it runs before anyone waits.
                let _ = engine.symbols("a", &Cancel::default());
            }
            Err(error) => shared.set_index(IndexState::Failed {
                reason: error.to_string(),
            }),
        }
    });
}
