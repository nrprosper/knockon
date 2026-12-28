use std::ffi::OsStr;
use std::io::{Read, Write};
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::{env, thread};

use crate::GitError;

const INHERITED: [&str; 4] = [
    "GIT_DIR",
    "GIT_WORK_TREE",
    "GIT_INDEX_FILE",
    "GIT_COMMON_DIR",
];

// The user's own settings must not change the output we read.
const PLAIN_OUTPUT: [&str; 8] = [
    "--no-pager",
    "--literal-pathspecs",
    "-c",
    "color.ui=false",
    "-c",
    "core.quotePath=false",
    "-c",
    "log.showSignature=false",
];

/// A Git worktree. Every call starts one `git` process and waits for it.
#[derive(Clone, Debug)]
pub struct Repository {
    root: PathBuf,
}

impl Repository {
    pub fn new(root: PathBuf) -> Self {
        Self { root }
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Where Git keeps its own files. A linked worktree has two folders.
    pub fn git_directories(&self) -> Result<Vec<PathBuf>, GitError> {
        let mut command = self.git(["rev-parse", "--path-format=absolute"]);
        let output = self.read(command.args(["--git-dir", "--git-common-dir"]))?;
        let mut found: Vec<_> = output
            .split(|byte| *byte == b'\n')
            .filter(|line| !line.is_empty())
            .map(path)
            .collect();
        found.dedup();
        Ok(found)
    }

    /// A command that talks to the user's terminal, with the user's own settings.
    pub fn interactive(&self) -> Command {
        let mut command = Command::new("git");
        command.arg("-C").arg(&self.root);
        for name in INHERITED {
            command.env_remove(name);
        }
        // Otherwise Git guesses an address from the name of the computer, and may ask the network.
        if env::var_os("EMAIL").is_none() {
            command.args(["-c", "user.useConfigOnly=true"]);
        }
        command
    }

    pub(crate) fn git<I: AsRef<OsStr>>(&self, arguments: impl IntoIterator<Item = I>) -> Command {
        let mut command = self.interactive();
        command
            .args(PLAIN_OUTPUT)
            .args(arguments)
            .env("GIT_OPTIONAL_LOCKS", "0")
            .env("GIT_NO_LAZY_FETCH", "1")
            .env("GIT_TERMINAL_PROMPT", "0")
            .env("LC_ALL", "C.UTF-8");
        // Switching a branch notes who did it, and must work without an address.
        if env::var_os("EMAIL").is_none() {
            command.env("EMAIL", "unknown");
        }
        command
    }

    pub(crate) fn read(&self, command: &mut Command) -> Result<Vec<u8>, GitError> {
        self.read_up_to(command, u64::MAX).map(|(output, _)| output)
    }

    /// Returns the output, and whether it was cut off at `limit` bytes.
    pub(crate) fn read_up_to(
        &self,
        command: &mut Command,
        limit: u64,
    ) -> Result<(Vec<u8>, bool), GitError> {
        let mut child = start(command.stdin(Stdio::null()))?;
        let complaints = read_in_background(child.stderr.take());
        let mut output = Vec::new();
        if let Some(stdout) = child.stdout.take() {
            stdout.take(limit).read_to_end(&mut output)?;
        }
        let is_cut = output.len() as u64 == limit;
        if is_cut {
            child.kill()?;
        }
        let status = child.wait()?;
        let complaints = complaints.join().unwrap_or_default();
        // `git diff --no-index` answers 1 when the files differ.
        if status.success() || is_cut || (status.code() == Some(1) && complaints.is_empty()) {
            return Ok((output, is_cut));
        }
        Err(refusal(status, &complaints, &output))
    }

    pub(crate) fn write(&self, command: &mut Command, input: &[u8]) -> Result<Vec<u8>, GitError> {
        let mut child = start(command.stdin(Stdio::piped()))?;
        let complaints = read_in_background(child.stderr.take());
        let output = read_in_background(child.stdout.take());
        if let Some(mut stdin) = child.stdin.take() {
            // Git may refuse before reading everything, and its own message says why.
            let _ = stdin.write_all(input);
        }
        let status = child.wait()?;
        let output = output.join().unwrap_or_default();
        if status.success() {
            return Ok(output);
        }
        let complaints = complaints.join().unwrap_or_default();
        Err(refusal(status, &complaints, &output))
    }
}

pub(crate) fn path(bytes: &[u8]) -> PathBuf {
    PathBuf::from(OsStr::from_bytes(bytes))
}

pub(crate) fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

fn start(command: &mut Command) -> Result<Child, GitError> {
    Ok(command
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?)
}

fn read_in_background(source: Option<impl Read + Send + 'static>) -> thread::JoinHandle<Vec<u8>> {
    thread::spawn(move || {
        let mut bytes = Vec::new();
        if let Some(mut source) = source {
            let _ = source.read_to_end(&mut bytes);
        }
        bytes
    })
}

fn refusal(status: ExitStatus, complaints: &[u8], output: &[u8]) -> GitError {
    let said = [complaints, output]
        .into_iter()
        .map(|bytes| text(bytes).trim().to_owned())
        .find(|said| !said.is_empty());
    GitError::Refused(said.unwrap_or_else(|| format!("git stopped with {status}")))
}
