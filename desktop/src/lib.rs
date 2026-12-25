//! A window that runs a coding agent on a copy of a project and shows what its work breaks.

pub mod agent;
pub mod findings;
#[cfg(feature = "measure")]
mod measure;
pub mod project;
pub mod text_file;
pub mod theme;
pub mod watch;
pub mod window;
