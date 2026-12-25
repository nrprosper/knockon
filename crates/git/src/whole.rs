use std::fs::File;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::{env, fs, io, process};

use crate::{GitError, Repository};

impl Repository {
    /// Everything that isn't committed as one patch, new files included.
    pub fn whole_patch(&self) -> Result<Vec<u8>, GitError> {
        self.patch_since("HEAD", &[])
    }

    /// What is different from a commit. Neither the files nor what is staged change.
    pub(crate) fn patch_since(&self, base: &str, but: &[PathBuf]) -> Result<Vec<u8>, GitError> {
        let index = Scratch::new();
        // A copy of the real index knows which files are unchanged without reading them.
        if let Some(folder) = self.git_directories()?.first() {
            let _ = index.fill(&folder.join("index"));
        }
        let git = |arguments: &[&str]| {
            let mut command = self.git(arguments);
            command.env("GIT_INDEX_FILE", &index.0);
            command
        };
        self.read(&mut git(&["add", "--all"]))?;
        if !but.is_empty() {
            let mut command = git(&["update-index", "--force-remove", "--"]);
            self.read(command.args(but))?;
        }
        let mut command = git(&["diff", "--cached", "--no-ext-diff", "--no-textconv"]);
        command.args([
            "--binary",
            "--unified=3",
            "--src-prefix=a/",
            "--dst-prefix=b/",
        ]);
        self.read(command.arg(base))
    }

    /// Changes files as the patch says, all of them or none. Git refuses a patch that doesn't fit.
    pub fn take_over(&self, patch: &[u8]) -> Result<(), GitError> {
        self.patch_files(patch, &[])
    }

    /// Takes a patch back. Git refuses when its lines have changed since.
    pub fn take_back(&self, patch: &[u8]) -> Result<(), GitError> {
        self.patch_files(patch, &["--reverse"])
    }

    fn patch_files(&self, patch: &[u8], more: &[&str]) -> Result<(), GitError> {
        let mut command = self.git(["apply", "--whitespace=nowarn"]);
        self.write(command.args(more), patch).map(drop)
    }
}

/// An index that nobody else sees, deleted when it is no longer used.
struct Scratch(PathBuf);

impl Scratch {
    fn new() -> Self {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let number = NEXT.fetch_add(1, Ordering::Relaxed);
        let name = format!("knockon-index-{}-{number}", process::id());
        Self(env::temp_dir().join(name))
    }

    /// Keeps the time of the real index, because Git reads files again that changed since then.
    fn fill(&self, real: &Path) -> io::Result<()> {
        let written = fs::metadata(real)?.modified()?;
        fs::copy(real, &self.0)?;
        File::options()
            .write(true)
            .open(&self.0)?
            .set_modified(written)
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}
