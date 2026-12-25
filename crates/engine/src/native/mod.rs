//! The native TypeScript 7 language server.

mod config;
mod engine;
mod ownership;
mod projects;
mod rpc;
mod uri;

pub use engine::NativeEngine;
