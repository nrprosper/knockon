//! Follows the edits in a folder: one thread reads them, another asks what they break.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use gpui_kit::base::async_util::Sender;
use gpui_kit::component::diff::DiffFile;
use knockon_ask::{Answer, AskError, Connection, Project, Question, Stopper, ask};
use knockon_git::{Copy, GitError, Repository};
use knockon_protocol::{ImpactPage, ImpactScope};

use crate::project::Engine;

/// Agents write several files in a row, and only the last state is worth checking.
const QUIET_FOR: Duration = Duration::from_millis(150);

/// Looking takes longer in a large project, so the pause grows with it.
const LOOK_EVERY: Duration = Duration::from_secs(1);
const PAUSE_PER_LOOK: u32 = 10;

/// A folder whose edits are followed.
#[derive(Clone)]
pub enum Folder {
    Project(Repository),
    Copy(Arc<Mutex<Copy>>),
}

pub enum News {
    /// The engine reads the project: how many of how many parts are done.
    Reading(u32, u32),
    Changed(Patch),
    Checked(Box<Checked>),
    Failed(String),
}

#[derive(Clone, Default)]
pub struct Patch {
    pub bytes: Arc<Vec<u8>>,
    pub files: Vec<DiffFile>,
}

impl Patch {
    /// The first line of a file that is different now, or its start.
    pub fn first_change(&self, file: &str) -> usize {
        let text = String::from_utf8_lossy(&self.bytes);
        let mut lines = text.lines();
        let header = format!("+++ b/{file}");
        let line = lines.find(|line| line.trim_end() == header);
        let hunk = line.and_then(|_| lines.next());
        let start = hunk.and_then(|hunk| hunk.split_once('+')?.1.split([',', ' ']).next());
        let start = start.and_then(|start| start.parse::<usize>().ok());
        let same = lines.take_while(|line| line.starts_with(' ')).count();
        start.map_or(1, |start| (start + same).max(1))
    }
}

pub struct Checked {
    /// The edits that were checked. Others may have come since.
    pub patch: Arc<Vec<u8>>,
    pub impact: ImpactPage,
    pub took: Duration,
}

/// Which engines answer about a folder.
#[derive(Clone)]
pub struct Engines {
    pub knockon: PathBuf,
    /// The one of the project, which also answers about its copies.
    pub shared: Engine,
    /// For a copy that is set up in another way than the project.
    pub own: Engine,
}

/// Follows a folder until it is dropped.
pub struct Watch {
    nudge: mpsc::Sender<()>,
    line: Arc<Line>,
}

impl Drop for Watch {
    fn drop(&mut self) {
        self.line.is_over.store(true, Ordering::Release);
        self.line.stopper().stop();
    }
}

impl Folder {
    pub fn root(&self) -> PathBuf {
        match self {
            Self::Project(repository) => repository.root().to_owned(),
            Self::Copy(copy) => lock(copy).root().to_owned(),
        }
    }

    pub fn patch(&self) -> Result<Vec<u8>, GitError> {
        match self {
            Self::Project(repository) => repository.whole_patch(),
            Self::Copy(copy) => {
                let copy = lock(copy);
                copy.gather()?;
                copy.patch()
            }
        }
    }

    fn connect(&self, engines: &Engines) -> Connection {
        match self {
            Self::Project(repository) => {
                engines.shared.connect(repository.root(), &engines.knockon)
            }
            Self::Copy(copy) => {
                let (project, root) = {
                    let copy = lock(copy);
                    (copy.project().root().to_owned(), copy.root().to_owned())
                };
                let connection = engines.shared.connect(&project, &engines.knockon);
                connection.about_copy(root)
            }
        }
    }
}

pub fn lock<T>(value: &Mutex<T>) -> MutexGuard<'_, T> {
    value.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Watch {
    pub fn start(folder: Folder, engines: Engines, news: Sender<News>) -> Self {
        let (nudge, nudges) = mpsc::channel();
        let hear = nudge.clone();
        let connection = folder.connect(&engines).on_change(move || {
            let _ = hear.send(());
        });
        let line = Arc::new(Line {
            stopper: Mutex::new(connection.stopper()),
            latest: Mutex::default(),
            is_ready: AtomicBool::new(false),
            is_over: AtomicBool::new(false),
        });
        let looker = Looker {
            folder: folder.clone(),
            news: news.clone(),
            nudges,
            line: line.clone(),
        };
        let checker = Checker {
            folder,
            engines,
            connection,
            news,
            nudge: nudge.clone(),
            line: line.clone(),
        };
        thread::spawn(move || looker.run());
        thread::spawn(move || checker.run());
        Self { nudge, line }
    }

    /// Something was probably written, so don't wait for the next look.
    pub fn look(&self) {
        let _ = self.nudge.send(());
    }

    /// The code around the edits is different now, so they are checked again.
    pub fn look_afresh(&self) {
        *lock(&self.line.latest) = None;
        self.look();
    }
}

/// What the two threads know of each other.
struct Line {
    stopper: Mutex<Stopper>,
    latest: Mutex<Option<Arc<Vec<u8>>>>,
    /// The daemon reports edits of the project from now on.
    is_ready: AtomicBool,
    is_over: AtomicBool,
}

impl Line {
    fn stopper(&self) -> Stopper {
        lock(&self.stopper).clone()
    }

    fn is_over(&self) -> bool {
        self.is_over.load(Ordering::Acquire)
    }
}

/// Reads the edits, without any engine.
struct Looker {
    folder: Folder,
    news: Sender<News>,
    nudges: Receiver<()>,
    line: Arc<Line>,
}

impl Looker {
    fn run(self) {
        while !self.line.is_over() {
            let started = Instant::now();
            if let Err(reason) = self.look() {
                let _ = self.news.try_send(News::Failed(reason));
            }
            let pause = LOOK_EVERY.max(started.elapsed() * PAUSE_PER_LOOK);
            if !self.wait(pause) {
                return;
            }
        }
    }

    fn look(&self) -> Result<(), String> {
        let bytes = self.folder.patch().map_err(|error| error.to_string())?;
        let mut latest = lock(&self.line.latest);
        if latest.as_ref().is_some_and(|latest| **latest == bytes) {
            return Ok(());
        }
        let files = DiffFile::parse(&String::from_utf8_lossy(&bytes));
        let files = files.map_err(|error| error.to_string())?;
        let bytes = Arc::new(bytes);
        *latest = Some(bytes.clone());
        drop(latest);
        let _ = self.news.try_send(News::Changed(Patch { bytes, files }));
        self.line.stopper().wake();
        Ok(())
    }

    /// Waits for a sign of an edit. Nobody gives one for a copy, so a pause is enough there.
    fn wait(&self, pause: Duration) -> bool {
        loop {
            match self.nudges.recv_timeout(pause) {
                Ok(()) => {
                    thread::sleep(QUIET_FOR);
                    while self.nudges.try_recv().is_ok() {}
                    return true;
                }
                Err(RecvTimeoutError::Disconnected) => return false,
                Err(RecvTimeoutError::Timeout) => {
                    let is_told = matches!(self.folder, Folder::Project(_))
                        && self.line.is_ready.load(Ordering::Acquire);
                    if !is_told {
                        return true;
                    }
                }
            }
            if self.line.is_over() {
                return false;
            }
        }
    }
}

/// Asks what the latest edits break.
struct Checker {
    folder: Folder,
    engines: Engines,
    connection: Connection,
    news: Sender<News>,
    nudge: mpsc::Sender<()>,
    line: Arc<Line>,
}

impl Checker {
    fn run(mut self) {
        if let Err(AskError::Failed(reason)) = self.follow() {
            self.tell(News::Failed(reason));
        }
    }

    fn tell(&self, news: News) {
        let _ = self.news.try_send(news);
    }

    fn follow(&mut self) -> Result<(), AskError> {
        self.wait_until_ready()?;
        self.line.is_ready.store(true, Ordering::Release);
        // Nobody reported the edits from before the engine was there.
        let _ = self.nudge.send(());
        let mut checked = None;
        loop {
            let latest = lock(&self.line.latest).clone();
            match latest {
                Some(patch) if !checked.as_ref().is_some_and(|it| Arc::ptr_eq(it, &patch)) => {
                    self.check(patch.clone())?;
                    checked = Some(patch);
                }
                _ => self.connection.wait_for_change()?,
            }
        }
    }

    fn wait_until_ready(&self) -> Result<(), AskError> {
        self.connection
            .wait_until_ready(&mut |done, total| self.tell(News::Reading(done, total)))
    }

    fn check(&mut self, patch: Arc<Vec<u8>>) -> Result<(), AskError> {
        let started = Instant::now();
        let root = self.folder.root();
        let project = Project {
            base: root.clone(),
            root,
        };
        let question = || Question::Impact(ImpactScope::Uncommitted);
        let mut answer = ask(question(), &project, &mut self.connection);
        if matches!(answer, Err(AskError::NeedsOwnEngine(_))) {
            let own = &self.engines.own;
            self.connection = own.connect(&project.root, &self.engines.knockon);
            *lock(&self.line.stopper) = self.connection.stopper();
            // It may have ended while there was nobody to stop.
            if self.line.is_over() {
                return Err(AskError::Stopped);
            }
            self.wait_until_ready()?;
            answer = ask(question(), &project, &mut self.connection);
        }
        match answer {
            Ok(Answer::Impact { impact, .. }) => {
                let took = started.elapsed();
                self.tell(News::Checked(Box::new(Checked {
                    patch,
                    impact,
                    took,
                })));
            }
            Ok(_) => {}
            // One refused question says nothing about the next.
            Err(AskError::Failed(reason)) => self.tell(News::Failed(reason)),
            Err(error) => return Err(error),
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_first_change_of_each_file() {
        let patch = "--- a/a.ts\n+++ b/a.ts\n@@ -12,4 +12,4 @@ class A {\n one\n two\n-three\n+3\n four\n\
                     --- /dev/null\n+++ b/new file.ts\t\n@@ -0,0 +1,2 @@\n+one\n+two\n";
        let patch = Patch {
            bytes: Arc::new(patch.as_bytes().to_vec()),
            files: Vec::new(),
        };
        assert_eq!(patch.first_change("a.ts"), 14);
        assert_eq!(patch.first_change("new file.ts"), 1);
        assert_eq!(patch.first_change("other.ts"), 1);
    }
}
