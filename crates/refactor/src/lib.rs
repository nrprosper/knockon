//! Plans changes to the code, and writes them once the user agrees. Nothing else in knockon
//! writes to a project's files.

mod draft;
mod error;
mod history;
mod meaning;
mod moves;
mod names;
mod patch;
mod paths;
mod plan;
mod project;
mod rename;
mod signature;
mod specifiers;
mod text;
mod write;

pub use error::RefactorError;
pub use history::History;
pub use moves::move_file;
pub use plan::Plan;
pub use project::Project;
pub use rename::rename;
pub use signature::{change_signature, signature};
