use std::{fmt, io};

#[derive(Debug)]
pub enum EngineError {
    Cancelled,
    NotReady,
    /// The user hasn't agreed to run the project's own TypeScript.
    NotAllowed,
    Stopped,
    InvalidPosition(String),
    Io(io::Error),
    Reported(String),
}

impl fmt::Display for EngineError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Cancelled => formatter.write_str("the query was cancelled"),
            Self::NotReady => formatter.write_str("the project is still being indexed"),
            Self::NotAllowed => {
                formatter.write_str("the project's own TypeScript isn't allowed to run")
            }
            Self::Stopped => formatter.write_str("the code engine stopped"),
            Self::InvalidPosition(reason) => write!(formatter, "invalid position: {reason}"),
            Self::Io(error) => write!(formatter, "the code engine failed: {error}"),
            Self::Reported(message) => write!(formatter, "the code engine reported: {message}"),
        }
    }
}

impl std::error::Error for EngineError {}

impl From<io::Error> for EngineError {
    fn from(error: io::Error) -> Self {
        Self::Io(error)
    }
}
