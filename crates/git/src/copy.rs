use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};
use std::{fs, mem};

use crate::repository::{path, text};
use crate::{GitError, Repository};

const PACKAGES: &str = "node_modules";
const MESSAGE: &str = "Where the work in this copy starts";

/// The project as it was at some moment, in a folder of its own where somebody else can work.
#[derive(Clone, Debug)]
pub struct Copy {
    original: Repository,
    copy: Repository,
    /// The commit that the work is compared with.
    base: String,
    earlier: Vec<String>,
    /// Installed packages, which are shared with the project.
    shared: Vec<PathBuf>,
}

impl Repository {
    /// Puts the project into a new folder, uncommitted edits included. The project doesn't change.
    pub fn copy_to(&self, folder: &Path) -> Result<Copy, GitError> {
        let base = self.read(&mut self.git(["rev-parse", "--verify", "HEAD^{commit}"]))?;
        let base = text(&base).trim().to_owned();
        // A hook is code of the project, and nobody asked to run it.
        let mut command = self.git(["-c", "core.hooksPath=/dev/null", "worktree", "add"]);
        command.args(["--quiet", "--detach"]).arg(folder).arg(&base);
        self.read(command.env("GIT_LFS_SKIP_SMUDGE", "1"))?;
        let copy = Self::new(folder.canonicalize()?);
        let shared = self.share_packages(&copy)?;
        let edits = self.whole_patch()?;
        let mut made = Copy {
            original: self.clone(),
            copy,
            base,
            earlier: Vec::new(),
            shared,
        };
        if !edits.is_empty() {
            made.copy.take_over(&edits)?;
            made.settle()?;
            made.earlier.clear();
        }
        Ok(made)
    }

    fn share_packages(&self, copy: &Self) -> Result<Vec<PathBuf>, GitError> {
        let mut command = self.git(["ls-files", "-z"]);
        let files = self.read(&mut command)?;
        let mut shared = Vec::new();
        for file in files.split(|byte| *byte == 0).map(path) {
            if file.file_name().is_none_or(|name| name != "package.json") {
                continue;
            }
            let packages = file.with_file_name(PACKAGES);
            let (installed, link) = (self.root().join(&packages), copy.root().join(&packages));
            if installed.is_dir() && !link.exists() && link.parent().is_some_and(Path::is_dir) {
                symlink(installed, link)?;
                shared.push(packages);
            }
        }
        Ok(shared)
    }
}

impl Copy {
    pub fn root(&self) -> &Path {
        self.copy.root()
    }

    /// Everything that is different from the start, new files and commits included.
    pub fn patch(&self) -> Result<Vec<u8>, GitError> {
        self.copy.patch_since(&self.base, &self.shared)
    }

    /// Makes commits of the copy uncommitted again, so that they are part of what is checked.
    pub fn gather(&self) -> Result<(), GitError> {
        if self.head()? == self.base {
            return Ok(());
        }
        let mut command = self.copy.git(["reset", "--quiet", "--soft"]);
        self.copy.read(command.arg(&self.base)).map(drop)
    }

    /// Starts from here: what was done until now no longer counts as a difference.
    pub fn settle(&mut self) -> Result<(), GitError> {
        self.copy.read(&mut self.copy.git(["add", "--all"]))?;
        if !self.shared.is_empty() {
            let mut command = self.copy.git(["update-index", "--force-remove", "--"]);
            self.copy.read(command.args(&self.shared))?;
        }
        let mut command = self.copy.git(["-c", "core.hooksPath=/dev/null"]);
        command.args(["-c", "commit.gpgSign=false", "-c", "user.name=knockon"]);
        command.args(["-c", "user.email=knockon@localhost", "commit", "--quiet"]);
        command.args(["--no-verify", "--allow-empty", "--message", MESSAGE]);
        self.copy.read(&mut command)?;
        let head = self.head()?;
        let base = mem::replace(&mut self.base, head);
        self.earlier.push(base);
        Ok(())
    }

    /// Takes the last [`Self::settle`] back.
    pub fn unsettle(&mut self) -> Result<(), GitError> {
        if let Some(base) = self.earlier.pop() {
            self.base = base;
        }
        self.gather()
    }

    fn head(&self) -> Result<String, GitError> {
        let head = self.copy.read(&mut self.copy.git(["rev-parse", "HEAD"]))?;
        Ok(text(&head).trim().to_owned())
    }

    /// Deletes the copy with everything that was done in it.
    pub fn delete(self) -> Result<(), GitError> {
        // Git would delete what is behind these links on some systems.
        for packages in &self.shared {
            let link = self.root().join(packages);
            if link.is_symlink() {
                fs::remove_file(link)?;
            }
        }
        let mut command = self.original.git(["worktree", "remove", "--force"]);
        self.original.read(command.arg(self.copy.root())).map(drop)
    }
}
