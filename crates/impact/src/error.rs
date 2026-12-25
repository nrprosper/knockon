use std::fmt;

use knockon_engine::EngineError;
use knockon_git::GitError;

#[derive(Debug)]
pub enum ImpactError {
    Engine(EngineError),
    Git(GitError),
}

impl fmt::Display for ImpactError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Engine(error) => error.fmt(formatter),
            Self::Git(error) => error.fmt(formatter),
        }
    }
}

impl std::error::Error for ImpactError {}

impl From<EngineError> for ImpactError {
    fn from(error: EngineError) -> Self {
        Self::Engine(error)
    }
}

impl From<GitError> for ImpactError {
    fn from(error: GitError) -> Self {
        Self::Git(error)
    }
}
