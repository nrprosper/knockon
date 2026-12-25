use std::path::PathBuf;

use knockon_protocol::{ClientMessage, Location, Query};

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
    OpenOutline(PathBuf),
    /// Asks the user whether this version of the project's own TypeScript may run.
    AskTrust(String),
}
