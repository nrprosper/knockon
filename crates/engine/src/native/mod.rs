//! The native TypeScript 7 language server.

mod answers;
mod config;
mod engine;
mod ownership;
mod problems;
mod projects;
mod queries;
mod rpc;
mod symbols;
mod uri;

pub use engine::NativeEngine;
