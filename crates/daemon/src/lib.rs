//! Keeps one project's code engine warm and serves it over a Unix socket.

mod lifecycle;
mod queries;
mod server;
mod session;
mod state;
mod watcher;

pub use lifecycle::create_private_directory;
pub use server::{Exit, Options, serve};
