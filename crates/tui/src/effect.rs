use std::path::PathBuf;

use crate::git::{Action, Look};

/// What the interface wants done. The runner does it, so the state stays easy to test.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Effect {
    Look(Look),
    Act(Action),
    Edit { file: PathBuf, line: u32 },
    CommitInEditor(String),
}
