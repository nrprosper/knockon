use std::env;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::Command;

/// Something to run, and how to show it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Program {
    /// Such as `dev` or `users.spec.ts`.
    pub title: String,
    /// The whole command, as the user would type it.
    pub shown: String,
    pub words: Vec<OsString>,
    pub folder: PathBuf,
    /// Where to look for programs before the usual places.
    pub search: Vec<PathBuf>,
    /// The user's own shell, and no code of the project.
    pub is_shell: bool,
}

impl Program {
    /// The user's own shell.
    pub fn shell(folder: &Path) -> Self {
        let shell = env::var_os("SHELL").filter(|shell| !shell.is_empty());
        let shell = shell.unwrap_or_else(|| "/bin/sh".into());
        let name = Path::new(&shell).file_name().unwrap_or(&shell);
        let name = name.to_string_lossy().into_owned();
        Self {
            title: name.clone(),
            shown: name,
            words: vec![shell],
            folder: folder.to_owned(),
            search: Vec::new(),
            is_shell: true,
        }
    }

    /// `starter` is a program that runs the words after its own.
    pub fn command(&self, starter: &[OsString]) -> Command {
        let mut words = starter.iter().chain(&self.words);
        let mut command = Command::new(words.next().map_or("true".as_ref(), OsString::as_os_str));
        command.args(words).current_dir(&self.folder);
        command.env("TERM", "xterm-256color");
        command.env("COLORTERM", "truecolor");
        command.env_remove("LINES").env_remove("COLUMNS");
        if !self.search.is_empty() {
            let usual = env::var_os("PATH").unwrap_or_default();
            let all = self.search.iter().cloned().chain(env::split_paths(&usual));
            // A folder with a colon in its name can't be searched.
            if let Ok(path) = env::join_paths(all) {
                command.env("PATH", path);
            }
        }
        command
    }
}
