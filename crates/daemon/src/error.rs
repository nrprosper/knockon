use std::fmt;
use std::path::PathBuf;

use knockon_engine::EngineError;
use knockon_git::GitError;
use knockon_impact::ImpactError;
use knockon_nest::NestError;
use knockon_protocol::{ErrorKind, Failure};
use knockon_refactor::RefactorError;

/// Why a query has no answer.
#[derive(Debug)]
pub enum AnswerError {
    Engine(EngineError),
    /// The question can't be answered as it was asked.
    Refused(String),
    /// A copy with other compiler options than the project.
    NeedsOwnEngine(PathBuf),
    Failed(String),
}

impl fmt::Display for AnswerError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Engine(error) => error.fmt(formatter),
            Self::Refused(reason) | Self::Failed(reason) => formatter.write_str(reason),
            Self::NeedsOwnEngine(file) => write!(
                formatter,
                "{} is different in this copy, so it needs an engine of its own",
                file.display()
            ),
        }
    }
}

impl From<EngineError> for AnswerError {
    fn from(error: EngineError) -> Self {
        Self::Engine(error)
    }
}

impl From<ImpactError> for AnswerError {
    fn from(error: ImpactError) -> Self {
        match error {
            ImpactError::Engine(error) => Self::Engine(error),
            ImpactError::Git(error) => Self::Refused(error.to_string()),
        }
    }
}

impl From<GitError> for AnswerError {
    fn from(error: GitError) -> Self {
        Self::Refused(error.to_string())
    }
}

impl From<NestError> for AnswerError {
    fn from(error: NestError) -> Self {
        ImpactError::from(error).into()
    }
}

impl From<RefactorError> for AnswerError {
    fn from(error: RefactorError) -> Self {
        match error {
            RefactorError::Engine(error) => Self::Engine(error),
            RefactorError::Git(error) => Self::Refused(error.to_string()),
            RefactorError::Refused(reason) => Self::Refused(reason),
            RefactorError::Io(error) => Self::Failed(error.to_string()),
        }
    }
}

impl From<&AnswerError> for Failure {
    fn from(error: &AnswerError) -> Self {
        let kind = match error {
            AnswerError::Engine(EngineError::Cancelled) => ErrorKind::Cancelled,
            AnswerError::Engine(EngineError::NotReady) => ErrorKind::NotReady,
            AnswerError::Engine(EngineError::NotAllowed) => ErrorKind::NotAllowed,
            AnswerError::Engine(EngineError::InvalidPosition(_)) | AnswerError::Refused(_) => {
                ErrorKind::InvalidRequest
            }
            AnswerError::NeedsOwnEngine(_) => ErrorKind::NeedsOwnEngine,
            AnswerError::Engine(_) | AnswerError::Failed(_) => ErrorKind::Engine,
        };
        Self {
            error: kind,
            message: error.to_string(),
        }
    }
}
