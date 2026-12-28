use std::path::PathBuf;

use knockon_protocol::{ClientMessage, Location, Query};
use knockon_run::{Program, Size};

use crate::questions::Topic;
use crate::work::{Action, Look};

/// What the interface wants done. The runner does it, so the state stays easy to test.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Effect {
    Look(Look),
    Act(Action),
    Edit {
        file: PathBuf,
        line: u32,
    },
    CommitInEditor(String),
    Send(ClientMessage),
    /// Starts a program in a terminal of its own.
    Start {
        id: u64,
        program: Box<Program>,
        size: Size,
    },

    // The app itself carries these out.
    Ask(Topic, Query),
    Drop(Topic),
    /// Looks up a name in the code.
    Find {
        name: String,
        place: Location,
        query: Query,
    },
    Open(Location),
    /// Asks for a new name of what is declared or used at a place.
    AskName(String, Location),
    /// Asks where a file should go.
    AskPath(PathBuf),
    /// Shows what a refactoring would change, under a title.
    Preview(String, Query),
    OpenOutline(PathBuf),
    /// Asks the user whether this version of the project's own TypeScript may run.
    AskTrust(String),
    /// Runs programs, if this project's code may run.
    Run(Vec<Program>),
    /// The same, after the user has just said so.
    TrustAndRun(Vec<Program>),
    /// Runs the test at a line, or all tests of a file.
    Test {
        file: PathBuf,
        line: Option<u32>,
    },
    Quit,
}
