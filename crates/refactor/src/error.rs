use std::{fmt, io};

use knockon_engine::EngineError;
use knockon_git::GitError;

#[derive(Debug)]
pub enum RefactorError {
    Engine(EngineError),
    Git(GitError),
    Io(io::Error),
    /// Why this can't be done, in words for the user.
    Refused(String),
}

pub type Result<T> = std::result::Result<T, RefactorError>;

pub fn refuse<T>(reason: impl Into<String>) -> Result<T> {
    Err(RefactorError::Refused(reason.into()))
}

impl fmt::Display for RefactorError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Engine(error) => error.fmt(formatter),
            Self::Git(error) => error.fmt(formatter),
            Self::Io(error) => error.fmt(formatter),
            Self::Refused(reason) => formatter.write_str(reason),
        }
    }
}

impl std::error::Error for RefactorError {}

impl From<EngineError> for RefactorError {
    fn from(error: EngineError) -> Self {
        Self::Engine(error)
    }
}

impl From<GitError> for RefactorError {
    fn from(error: GitError) -> Self {
        Self::Git(error)
    }
}

impl From<io::Error> for RefactorError {
    fn from(error: io::Error) -> Self {
        Self::Io(error)
    }
}
