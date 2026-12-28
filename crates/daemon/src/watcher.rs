use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::sync::{Arc, Weak};
use std::thread;
use std::time::{Duration, Instant};

use knockon_engine::{ChangeKind, FileChange, is_skipped};
use knockon_git::Repository;
use notify::event::{EventKind, ModifyKind, RenameMode};
use notify::{Event, RecommendedWatcher, RecursiveMode, Watcher};

use crate::edits::Edits;
use crate::state::Shared;

const QUIET_FOR: Duration = Duration::from_millis(30);
const LONGEST_BATCH: Duration = Duration::from_millis(300);
const IDLE_CHECK: Duration = Duration::from_secs(1);
const WATCHED: [&str; 7] = ["ts", "tsx", "mts", "cts", "js", "jsx", "json"];

type Events = Receiver<notify::Result<Event>>;

/// Watches the project's own folders and Git's state. Dependencies and build output are left out.
pub struct ProjectWatcher {
    watcher: RecommendedWatcher,
    events: Events,
    git: Vec<PathBuf>,
}

#[derive(Default)]
struct Batch {
    changes_workspace: bool,
    /// Someone waits until everything before this has been passed on.
    mark: Option<u64>,
    code: HashMap<PathBuf, ChangeKind>,
}

impl ProjectWatcher {
    pub fn start(root: &Path, edits: &Edits) -> notify::Result<Self> {
        let (sender, events) = mpsc::channel();
        let mut watcher = notify::recommended_watcher(sender)?;
        for directory in directories(root) {
            watcher.watch(&directory, RecursiveMode::NonRecursive)?;
        }
        watcher.watch(edits.prepare()?, RecursiveMode::NonRecursive)?;
        // Outside Git there is simply nothing more to watch.
        let git = Repository::new(root.to_owned())
            .git_directories()
            .unwrap_or_default();
        for directory in &git {
            watcher.watch(directory, RecursiveMode::NonRecursive)?;
            let refs = directory.join("refs");
            if refs.is_dir() {
                watcher.watch(&refs, RecursiveMode::Recursive)?;
            }
        }
        Ok(Self {
            watcher,
            events,
            git,
        })
    }

    pub fn run_in_background(self, shared: &Arc<Shared>) {
        shared.edits.start();
        let shared = Arc::downgrade(shared);
        thread::spawn(move || self.run(&shared));
    }

    /// Passes changes on until the daemon stops.
    fn run(mut self, shared: &Weak<Shared>) {
        let mut waiting = HashMap::new();
        let mut mark = None;
        loop {
            let is_waiting = !waiting.is_empty() || mark.is_some();
            let is_mark = |path: &Path| shared.upgrade()?.edits.mark(path);
            let Some(batch) = self.next_batch(is_waiting, &is_mark) else {
                return;
            };
            let Some(shared) = Weak::upgrade(shared) else {
                return;
            };
            mark = batch.mark.max(mark);
            if batch.changes_workspace {
                shared.announce_change();
            }
            for (file, kind) in batch.code {
                record(&mut waiting, file, kind);
            }
            // Edits made while indexing wait here until the engine can take them.
            let Some(engine) = shared.engine() else {
                continue;
            };
            if !waiting.is_empty() {
                let changes: Vec<_> = waiting
                    .drain()
                    .map(|(file, kind)| FileChange { file, kind })
                    .collect();
                if let Err(error) = engine.files_changed(&changes) {
                    eprintln!("the engine missed a change: {error}");
                }
            }
            if let Some(mark) = mark.take() {
                shared.edits.saw(mark);
            }
        }
    }

    fn next_batch(
        &mut self,
        is_waiting: bool,
        is_mark: &dyn Fn(&Path) -> Option<u64>,
    ) -> Option<Batch> {
        let mut batch = Batch::default();
        let mut wait = if is_waiting { QUIET_FOR } else { IDLE_CHECK };
        let mut deadline = None;
        loop {
            match self.events.recv_timeout(wait) {
                Ok(Ok(event)) => {
                    batch.mark = event.paths.first().and_then(|path| is_mark(path));
                    if batch.mark.is_some() {
                        return Some(batch);
                    }
                    self.collect(&event, &mut batch);
                }
                Ok(Err(error)) => eprintln!("file watching: {error}"),
                Err(RecvTimeoutError::Timeout) => return Some(batch),
                Err(RecvTimeoutError::Disconnected) => return None,
            }
            if batch.changes_workspace {
                let deadline = *deadline.get_or_insert_with(|| Instant::now() + LONGEST_BATCH);
                wait = QUIET_FOR.min(deadline.saturating_duration_since(Instant::now()));
            }
        }
    }

    fn collect(&mut self, event: &Event, batch: &mut Batch) {
        let Some(kind) = change_kind(event.kind) else {
            return;
        };
        for path in &event.paths {
            if self.git.iter().any(|git| path.starts_with(git)) {
                batch.changes_workspace |= is_git_state(path);
                continue;
            }
            batch.changes_workspace = true;
            if kind == ChangeKind::Created && path.is_dir() {
                self.add_directory(path, &mut batch.code);
            } else if is_watched(path) {
                record(&mut batch.code, path.clone(), kind);
            }
        }
    }

    fn add_directory(&mut self, path: &Path, batch: &mut HashMap<PathBuf, ChangeKind>) {
        if path
            .file_name()
            .is_some_and(|name| is_skipped(&name.to_string_lossy()))
        {
            return;
        }
        for directory in directories(path) {
            if let Err(error) = self.watcher.watch(&directory, RecursiveMode::NonRecursive) {
                eprintln!("can't watch {}: {error}", directory.display());
            }
            for file in files(&directory).filter(|file| is_watched(file)) {
                record(batch, file, ChangeKind::Created);
            }
        }
    }
}

// Editors often save by deleting and recreating a file, which is just a change.
fn record(batch: &mut HashMap<PathBuf, ChangeKind>, file: PathBuf, kind: ChangeKind) {
    batch
        .entry(file)
        .and_modify(|known| {
            *known = match (*known, kind) {
                (ChangeKind::Deleted, ChangeKind::Created) => ChangeKind::Changed,
                (ChangeKind::Created, ChangeKind::Changed) => ChangeKind::Created,
                (_, latest) => latest,
            }
        })
        .or_insert(kind);
}

fn change_kind(kind: EventKind) -> Option<ChangeKind> {
    match kind {
        EventKind::Create(_) | EventKind::Modify(ModifyKind::Name(RenameMode::To)) => {
            Some(ChangeKind::Created)
        }
        EventKind::Remove(_) | EventKind::Modify(ModifyKind::Name(RenameMode::From)) => {
            Some(ChangeKind::Deleted)
        }
        EventKind::Modify(ModifyKind::Data(_)) => Some(ChangeKind::Changed),
        _ => None,
    }
}

// Git writes a lock file first and renames it, so only the final name counts.
fn is_git_state(path: &Path) -> bool {
    let is_reference = path.iter().any(|part| part == "refs");
    let is_lock = path
        .extension()
        .is_some_and(|extension| extension == "lock");
    let is_known = path.file_name().is_some_and(|name| {
        ["HEAD", "index", "packed-refs", "MERGE_HEAD"]
            .iter()
            .any(|known| name == *known)
    });
    !is_lock && (is_reference || is_known)
}

fn is_watched(path: &Path) -> bool {
    path.extension()
        .is_some_and(|extension| WATCHED.iter().any(|known| extension == *known))
}

fn directories(root: &Path) -> Vec<PathBuf> {
    let mut found = vec![root.to_owned()];
    let mut next = 0;
    while next < found.len() {
        let children = fs::read_dir(&found[next]).into_iter().flatten().flatten();
        let children: Vec<_> = children
            .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_dir()))
            .filter(|entry| !is_skipped(&entry.file_name().to_string_lossy()))
            .map(|entry| entry.path())
            .collect();
        found.extend(children);
        next += 1;
    }
    found
}

fn files(directory: &Path) -> impl Iterator<Item = PathBuf> {
    fs::read_dir(directory)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_file()))
        .map(|entry| entry.path())
}
