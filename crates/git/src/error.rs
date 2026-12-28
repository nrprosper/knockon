use std::{fmt, io};

#[derive(Debug)]
pub enum GitError {
    Missing,
    Io(io::Error),
    /// Git refused, in its own words.
    Refused(String),
    Unreadable(&'static str),
}

impl fmt::Display for GitError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Missing => formatter.write_str("git is not installed"),
            Self::Io(error) => write!(formatter, "can't run git: {error}"),
            Self::Refused(message) => formatter.write_str(message),
            Self::Unreadable(what) => write!(formatter, "can't read git's {what}"),
        }
    }
}

impl std::error::Error for GitError {}

impl From<io::Error> for GitError {
    fn from(error: io::Error) -> Self {
        if error.kind() == io::ErrorKind::NotFound {
            Self::Missing
        } else {
            Self::Io(error)
        }
    }
}
