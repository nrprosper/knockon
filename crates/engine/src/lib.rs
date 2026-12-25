//! Code intelligence behind one trait, so the engine can be replaced.

mod cancel;
mod copied;
mod engine;
mod error;
pub mod native;
mod skipped;
mod syntax;

pub use cancel::Cancel;
pub use copied::{Copied, Edited};
pub use engine::{
    ChangeKind, CodeEngine, Declaration, FileChange, FoundSymbols, OnProblems, OnProgress, Origin,
    Position, Role, TextEdit, Version,
};
pub use error::EngineError;
pub use skipped::is_skipped;
pub use syntax::{Kind, Node, RawNode, Syntax};
