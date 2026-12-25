use std::fmt;

use knockon_git::GitError;

#[derive(Debug, PartialEq, Eq)]
pub enum AskError {
    /// Whoever asked doesn't want to know any more.
    Stopped,
    /// The project's daemon can't answer for this copy, but one of its own can.
    NeedsOwnEngine(String),
    /// Why there is no answer, and what to ask instead where that is known.
    Failed(String),
}

impl AskError {
    pub fn new(reason: impl Into<String>) -> Self {
        Self::Failed(reason.into())
    }
}

impl fmt::Display for AskError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::Stopped => "stopped",
            Self::NeedsOwnEngine(reason) | Self::Failed(reason) => reason,
        })
    }
}

impl From<GitError> for AskError {
    fn from(error: GitError) -> Self {
        Self::Failed(error.to_string())
    }
}
