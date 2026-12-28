//! Edits files of a project for a moment.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::{fs, io};

/// A file with other text, until this is dropped.
pub struct Edited {
    file: PathBuf,
    before: Vec<u8>,
}

impl Edited {
    pub fn new(file: &Path, text: &str) -> io::Result<Self> {
        let before = fs::read(file)?;
        let edited = Self {
            file: file.to_owned(),
            before,
        };
        fs::write(file, text)?;
        Ok(edited)
    }
}

impl Drop for Edited {
    fn drop(&mut self) {
        if let Err(error) = fs::write(&self.file, &self.before) {
            eprintln!("can't put {} back: {error}", self.file.display());
        }
    }
}

// Someone's work must never be mixed with test edits.
pub fn refuse_edits(project: &Path) -> io::Result<()> {
    let status = Command::new("git")
        .arg("-C")
        .arg(project)
        .args(["status", "--porcelain"])
        .output()?;
    if status.status.success() && status.stdout.is_empty() {
        return Ok(());
    }
    let reason = "this measurement edits files, so the project must have no changes of its own";
    Err(io::Error::other(reason))
}
