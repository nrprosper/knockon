//! Reads source code well enough to colour it and to move between names.

mod lexer;
mod source;

pub use lexer::Kind;
pub use source::{Source, is_code, read_lines};
