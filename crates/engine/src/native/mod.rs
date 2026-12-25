//! The native TypeScript 7 language server.

mod answers;
mod compiler;
mod config;
mod confirm;
mod declarations;
mod description;
mod edits;
mod engine;
mod kept;
mod origins;
mod ownership;
mod problems;
mod projects;
mod queries;
mod rpc;
mod scratch;
mod symbols;
mod syntax;
mod trees;
mod uri;
mod versions;

pub use engine::NativeEngine;
