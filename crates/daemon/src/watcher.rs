use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::sync::{Arc, Weak};
use std::time::Duration;

use knockon_engine::{ChangeKind, CodeEngine, FileChange, is_skipped};
use notify::event::{EventKind, ModifyKind, RenameMode};
use notify::{Event, RecommendedWatcher, RecursiveMode, Watcher};

const QUIET_FOR: Duration = Duration::from_millis(30);
const WATCHED: [&str; 7] = ["ts", "tsx", "mts", "cts", "js", "jsx", "json"];

type Events = Receiver<notify::Result<Event>>;

/// Watches the project's own folders. Dependencies and build output are left out.
pub struct ProjectWatcher {
    watcher: RecommendedWatcher,
    events: Events,
}

impl ProjectWatcher {
    pub fn start(root: &Path) -> notify::Result<Self> {
        let (sender, events) = mpsc::channel();
        let mut watcher = notify::recommended_watcher(sender)?;
        for directory in directories(root) {
            watcher.watch(&directory, RecursiveMode::NonRecursive)?;
        }
        Ok(Self { watcher, events })
    }

    /// Passes changes on until the engine is dropped.
    pub fn run(mut self, engine: &Weak<dyn CodeEngine>) {
        while let Some(changes) = self.next_batch(engine) {
            let Some(engine) = Weak::upgrade(engine) else {
                return;
            };
            if !changes.is_empty() && engine.files_changed(&changes).is_err() {
                return;
            }
        }
    }

    fn next_batch(&mut self, engine: &Weak<dyn CodeEngine>) -> Option<Vec<FileChange>> {
        let mut batch = HashMap::new();
        loop {
            let wait = if batch.is_empty() {
                Duration::from_secs(1)
            } else {
                QUIET_FOR
            };
            match self.events.recv_timeout(wait) {
                Ok(Ok(event)) => self.collect(&event, &mut batch),
                Ok(Err(error)) => eprintln!("file watching: {error}"),
                Err(RecvTimeoutError::Timeout) if !batch.is_empty() => break,
                Err(RecvTimeoutError::Timeout) if engine.strong_count() == 0 => return None,
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return None,
            }
        }
        Some(
            batch
                .into_iter()
                .map(|(file, kind)| FileChange { file, kind })
                .collect(),
        )
    }

    fn collect(&mut self, event: &Event, batch: &mut HashMap<PathBuf, ChangeKind>) {
        let Some(kind) = change_kind(event.kind) else {
            return;
        };
        for path in &event.paths {
            if kind == ChangeKind::Created && path.is_dir() {
                self.add_directory(path, batch);
            } else if is_watched(path) {
                record(batch, path.clone(), kind);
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

pub fn watch(watcher: ProjectWatcher, engine: &Arc<dyn CodeEngine>) {
    let engine = Arc::downgrade(engine);
    std::thread::spawn(move || watcher.run(&engine));
}
