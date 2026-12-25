use std::fmt;

use knockon_engine::EngineError;
use knockon_git::GitError;

#[derive(Debug)]
pub enum NestError {
    Engine(EngineError),
    Git(GitError),
}

impl fmt::Display for NestError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Engine(error) => error.fmt(formatter),
            Self::Git(error) => error.fmt(formatter),
        }
    }
}

impl std::error::Error for NestError {}

impl From<EngineError> for NestError {
    fn from(error: EngineError) -> Self {
        Self::Engine(error)
    }
}

impl From<GitError> for NestError {
    fn from(error: GitError) -> Self {
        Self::Git(error)
    }
}
