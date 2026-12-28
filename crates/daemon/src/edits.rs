use std::fs::{self, File};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Condvar, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

const PATIENCE: Duration = Duration::from_secs(5);

/// Knows when every edit up to now has reached the engine.
///
/// The system reports changes in order. So once an empty file made here is reported, everything
/// that was written before it has been too.
pub struct Edits {
    folder: PathBuf,
    marks: Mutex<Marks>,
    has_changed: Condvar,
}

#[derive(Default)]
struct Marks {
    made: u64,
    seen: u64,
    is_watched: bool,
}

impl Edits {
    pub fn new(folder: PathBuf) -> Self {
        Self {
            folder,
            marks: Mutex::default(),
            has_changed: Condvar::new(),
        }
    }

    /// Returns the folder to watch, emptied of what a killed daemon left.
    pub fn prepare(&self) -> io::Result<&Path> {
        self.clear();
        fs::create_dir(&self.folder)?;
        Ok(&self.folder)
    }

    pub fn clear(&self) {
        let _ = fs::remove_dir_all(&self.folder);
    }

    pub fn start(&self) {
        self.lock().is_watched = true;
    }

    /// Waits until the engine knows everything that was written before.
    pub fn wait(&self) -> io::Result<()> {
        let mut marks = self.lock();
        if !marks.is_watched {
            return Err(io::Error::other("edits made since the start aren't seen"));
        }
        marks.made += 1;
        let mark = marks.made;
        File::create(self.folder.join(mark.to_string()))?;
        let is_missing = |marks: &mut Marks| marks.seen < mark;
        let waited = self
            .has_changed
            .wait_timeout_while(marks, PATIENCE, is_missing);
        if waited.unwrap_or_else(PoisonError::into_inner).1.timed_out() {
            return Err(io::Error::other("the latest edits haven't been read yet"));
        }
        Ok(())
    }

    /// The number of a mark, when the path is one.
    pub fn mark(&self, path: &Path) -> Option<u64> {
        path.strip_prefix(&self.folder).ok()?.to_str()?.parse().ok()
    }

    pub fn saw(&self, mark: u64) {
        let _ = fs::remove_file(self.folder.join(mark.to_string()));
        let mut marks = self.lock();
        marks.seen = marks.seen.max(mark);
        self.has_changed.notify_all();
    }

    fn lock(&self) -> MutexGuard<'_, Marks> {
        self.marks.lock().unwrap_or_else(PoisonError::into_inner)
    }
}
