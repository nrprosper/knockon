//! Code intelligence behind one trait, so the engine can be replaced.

mod cancel;
mod engine;
mod error;
pub mod native;
mod skipped;

pub use cancel::Cancel;
pub use engine::{
    ChangeKind, CodeEngine, FileChange, FoundSymbols, OnProblems, OnProgress, Position,
};
pub use error::EngineError;
pub use skipped::is_skipped;
