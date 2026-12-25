use std::path::PathBuf;
use std::sync::{Arc, Mutex, PoisonError};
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

/// Reading a large project takes a while, and edits are shown meanwhile.
const LOOK_EVERY: Duration = Duration::from_secs(1);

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

pub struct Checked {
    pub impact: ImpactPage,
    pub took: Duration,
}

/// Follows a folder until it is dropped.
pub struct Watch(Stopper);

impl Drop for Watch {
    fn drop(&mut self) {
        self.0.stop();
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
}

pub fn lock(copy: &Mutex<Copy>) -> std::sync::MutexGuard<'_, Copy> {
    copy.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Watch {
    pub fn start(folder: Folder, knockon: PathBuf, engine: &Engine, news: Sender<News>) -> Self {
        let connection = engine.connect(&folder.root(), &knockon);
        let stopper = connection.stopper();
        let edits = Edits {
            folder,
            news,
            seen: None,
        };
        let follower = Follower { edits, connection };
        thread::spawn(move || follower.run());
        Self(stopper)
    }
}

/// What is known about the edits of a folder, without any engine.
struct Edits {
    folder: Folder,
    news: Sender<News>,
    seen: Option<Arc<Vec<u8>>>,
}

impl Edits {
    /// Whether there is something new to check.
    fn look(&mut self) -> Result<bool, AskError> {
        let bytes = Arc::new(self.folder.patch()?);
        if self.seen.as_ref() == Some(&bytes) {
            return Ok(false);
        }
        self.seen = Some(bytes.clone());
        let files = DiffFile::parse(&String::from_utf8_lossy(&bytes))
            .map_err(|error| AskError::Failed(error.to_string()))?;
        self.tell(News::Changed(Patch { bytes, files }));
        Ok(true)
    }

    fn tell(&self, news: News) {
        let _ = self.news.try_send(news);
    }
}

struct Follower {
    edits: Edits,
    connection: Connection,
}

impl Follower {
    fn run(mut self) {
        let result = self.follow();
        if let Err(AskError::Failed(reason)) = result {
            self.edits.tell(News::Failed(reason));
        }
    }

    fn follow(&mut self) -> Result<(), AskError> {
        let edits = &mut self.edits;
        let mut has_edits = edits.look()?;
        let mut looked = Instant::now();
        self.connection.wait_until_ready(&mut |done, total| {
            edits.tell(News::Reading(done, total));
            if looked.elapsed() > LOOK_EVERY {
                has_edits |= edits.look().unwrap_or(false);
                looked = Instant::now();
            }
        })?;
        // Nobody reported the edits from before the engine was there.
        has_edits |= self.edits.look()?;
        loop {
            if has_edits {
                self.check()?;
            }
            self.connection.wait_for_change()?;
            thread::sleep(QUIET_FOR);
            has_edits = self.edits.look()?;
        }
    }

    fn check(&mut self) -> Result<(), AskError> {
        let started = Instant::now();
        let root = self.edits.folder.root();
        let project = Project {
            base: root.clone(),
            root,
        };
        let question = Question::Impact(ImpactScope::Uncommitted);
        match ask(question, &project, &mut self.connection) {
            Ok(Answer::Impact { impact, .. }) => {
                let took = started.elapsed();
                self.edits
                    .tell(News::Checked(Box::new(Checked { impact, took })));
            }
            Ok(_) => {}
            // One refused question says nothing about the next.
            Err(AskError::Failed(reason)) => self.edits.tell(News::Failed(reason)),
            Err(error) => return Err(error),
        }
        Ok(())
    }
}
