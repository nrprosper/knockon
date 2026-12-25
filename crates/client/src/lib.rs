//! Connects to the daemon of a project, and starts it when it isn't running.

mod connection;
mod runtime;

pub use connection::{Client, ClientEvent, LaunchDaemon};
pub use runtime::{runtime_directory, state_directory};
