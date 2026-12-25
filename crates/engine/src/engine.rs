use std::path::PathBuf;

use knockon_protocol::Location;

use crate::{Cancel, EngineError};

/// Reports how many parts of the project are loaded, out of how many.
pub type OnProgress = Box<dyn Fn(u32, u32) + Send>;

/// Lines and columns count from 1, and columns count UTF-16 units.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Position {
    pub file: PathBuf,
    pub line: u32,
    pub column: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChangeKind {
    Created,
    Changed,
    Deleted,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileChange {
    pub file: PathBuf,
    pub kind: ChangeKind,
}

pub trait CodeEngine: Send + Sync {
    fn file_count(&self) -> u32;

    /// Finds every place that uses the symbol, including its declaration.
    fn usages(&self, position: &Position, cancel: &Cancel) -> Result<Vec<Location>, EngineError>;

    fn files_changed(&self, changes: &[FileChange]) -> Result<(), EngineError>;
}
