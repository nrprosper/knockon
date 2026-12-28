use std::io;
use std::path::PathBuf;

use crate::lifecycle::create_private_directory;

/// Remembers whether the user lets this project's own TypeScript run.
pub struct Trust {
    file: PathBuf,
}

impl Trust {
    pub fn new(file: PathBuf) -> Self {
        Self { file }
    }

    /// Nothing until the user has been asked.
    pub fn is_allowed(&self) -> Option<bool> {
        match std::fs::read_to_string(&self.file).ok()?.trim() {
            "allowed" => Some(true),
            "refused" => Some(false),
            _ => None,
        }
    }

    pub fn set(&self, is_allowed: bool) -> io::Result<()> {
        if let Some(directory) = self.file.parent() {
            create_private_directory(directory)?;
        }
        let answer = if is_allowed { "allowed\n" } else { "refused\n" };
        std::fs::write(&self.file, answer)
    }
}
