use std::path::{Component, Path, PathBuf};

use crate::AskError;

/// Which project is asked about, and where paths start.
#[derive(Clone, Debug)]
pub struct Project {
    pub root: PathBuf,
    /// The folder that relative paths belong to.
    pub base: PathBuf,
}

impl Project {
    /// The full path of something in the project that exists.
    pub(crate) fn find(&self, path: &Path) -> Result<PathBuf, AskError> {
        // A path from an answer starts at the root, wherever the question comes from.
        let found = [&self.base, &self.root]
            .iter()
            .find_map(|folder| folder.join(path).canonicalize().ok());
        let Some(found) = found else {
            return Err(AskError::Failed(format!("there is no {}", path.display())));
        };
        self.inside(found, path)
    }

    /// The full path of something that may not exist yet.
    pub(crate) fn place(&self, path: &Path) -> Result<PathBuf, AskError> {
        let mut full = PathBuf::new();
        for part in self.base.join(path).components() {
            match part {
                Component::ParentDir => drop(full.pop()),
                Component::CurDir => {}
                part => full.push(part),
            }
        }
        self.inside(full, path)
    }

    fn inside(&self, full: PathBuf, path: &Path) -> Result<PathBuf, AskError> {
        if full.starts_with(&self.root) {
            return Ok(full);
        }
        let reason = format!("{} is outside the project", path.display());
        Err(AskError::Failed(reason))
    }

    pub(crate) fn shorten<'a>(&self, path: &'a Path) -> &'a Path {
        path.strip_prefix(&self.root).unwrap_or(path)
    }
}
