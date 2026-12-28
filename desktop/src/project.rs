use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex, PoisonError};
use std::{env, io, thread};

use knockon_ask::Connection;
use knockon_client::{runtime_directory, state_directory};
use knockon_protocol::Endpoint;
use knockon_run::Editor;

/// The project in the window, and the programs that help with it.
#[derive(Clone, Debug)]
pub struct Project {
    pub root: PathBuf,
    /// Where agents get their copies.
    pub copies: PathBuf,
    pub programs: Programs,
}

#[derive(Clone, Debug)]
pub struct Programs {
    /// The terminal version, which holds the engine.
    pub knockon: PathBuf,
    pub agent: PathBuf,
    /// The Claude Code that the agent's adapter starts.
    pub claude: Option<PathBuf>,
    /// The user's own editor, if one with a window is there.
    pub editor: Option<Editor>,
}

impl Project {
    pub fn open(folder: &Path) -> io::Result<Self> {
        let folder = folder.canonicalize()?;
        let mut parents = folder.ancestors();
        let root = parents.find(|parent| parent.join(".git").exists());
        let root = root.ok_or_else(|| {
            io::Error::other(format!("{} is not in a Git project", folder.display()))
        })?;
        let state = state_directory().ok_or_else(|| io::Error::other("there is no home folder"))?;
        Ok(Self {
            root: root.to_owned(),
            copies: state.join("knockon/copies"),
            programs: Programs::find()?,
        })
    }

    pub fn name(&self) -> String {
        let name = self.root.file_name().unwrap_or_default();
        name.to_string_lossy().into_owned()
    }

    /// A folder for a copy, which doesn't exist yet.
    pub fn new_copy(&self) -> io::Result<PathBuf> {
        std::fs::create_dir_all(&self.copies)?;
        let mut numbers = 1..;
        let free = numbers.find_map(|number| {
            let folder = self.copies.join(format!("{}-{number}", self.name()));
            (!folder.exists()).then_some(folder)
        });
        free.ok_or_else(|| io::Error::other("there is no free folder"))
    }
}

impl Programs {
    fn find() -> io::Result<Self> {
        let needed = |variable: &str, name: &str| {
            let missing = || {
                io::Error::other(format!(
                    "can't find the program {name}, see https://github.com/nrprosper/knockon/blob/main/docs/install-desktop.md"
                ))
            };
            find(variable, name).ok_or_else(missing)
        };
        Ok(Self {
            knockon: needed("KNOCKON_PROGRAM", "knockon")?,
            agent: needed("KNOCKON_AGENT", "claude-agent-acp")?,
            claude: find("CLAUDE_CODE_EXECUTABLE", "claude"),
            editor: Editor::with_window(),
        })
    }
}

/// What a variable names, or a program beside this one, or one on the path.
fn find(variable: &str, name: &str) -> Option<PathBuf> {
    if let Some(program) = env::var_os(variable) {
        return PathBuf::from(program).canonicalize().ok();
    }
    let beside = env::current_exe().ok();
    let beside = beside.and_then(|program| Some(program.parent()?.to_owned()));
    let path: OsString = env::var_os("PATH").unwrap_or_default();
    let mut folders = beside.into_iter().chain(env::split_paths(&path));
    folders.find_map(|folder| {
        let program = folder.join(name);
        program.is_file().then_some(program)
    })
}

/// The engine of one folder. It ends with this if it was started here.
#[derive(Clone, Default)]
pub struct Engine(Arc<Mutex<Option<Child>>>);

impl Engine {
    pub fn connect(&self, root: &Path, knockon: &Path) -> Connection {
        let endpoint = Endpoint::new(&runtime_directory(), root);
        let (root, knockon, started) = (root.to_owned(), knockon.to_owned(), self.0.clone());
        let launch = move || {
            let mut daemon = Command::new(&knockon);
            daemon.arg("daemon").arg(&root).stdin(Stdio::null());
            let daemon = daemon.stdout(Stdio::null()).stderr(Stdio::null()).spawn()?;
            let mut started = started.lock().unwrap_or_else(PoisonError::into_inner);
            if let Some(earlier) = started.replace(daemon) {
                wait_for(earlier);
            }
            Ok(())
        };
        Connection::open(endpoint, "desktop", Box::new(launch))
    }

    /// Ends the daemon of a folder that is about to go away.
    pub fn stop(&self) {
        let mut started = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(mut daemon) = started.take() {
            let _ = daemon.kill();
            wait_for(daemon);
        }
    }
}

fn wait_for(mut program: Child) {
    thread::spawn(move || program.wait());
}
