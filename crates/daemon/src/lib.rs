//! Keeps one project's code engine warm and serves it over a Unix socket.

mod answers;
mod copies;
mod edits;
mod error;
mod lifecycle;
mod queries;
mod refactors;
mod server;
mod session;
mod state;
mod trust;
mod watcher;

pub use lifecycle::create_private_directory;
pub use server::{Exit, Options, serve};
