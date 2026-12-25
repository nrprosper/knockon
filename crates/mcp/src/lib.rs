//! Lets coding agents ask knockon through the Model Context Protocol. No tool writes anything.

mod messages;
mod server;
mod tools;

pub use server::{Daemon, serve};
