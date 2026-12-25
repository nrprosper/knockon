//! Asks the daemon one question and gives a whole answer, as text or as JSON.

mod answer;
mod connection;
mod error;
mod project;
mod question;
mod target;
mod text;

pub use answer::Answer;
pub use connection::{Connection, Stopper};
pub use error::AskError;
pub use project::Project;
pub use question::{NestPart, Question, ask};
pub use target::Target;
