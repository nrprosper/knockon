//! Runs the `git` binary and turns its output into types. It never discards work.

mod blame;
mod branch;
mod catch_up;
mod commit;
mod compare;
mod copy;
mod diff;
mod edits;
mod error;
mod files;
mod log;
mod patch;
mod repository;
mod search;
mod status;
mod whole;

pub use blame::{Blame, BlameCommit, BlameLine};
pub use branch::{Branch, Place, Tracking};
pub use catch_up::Conflicts;
pub use compare::Difference;
pub use copy::Copy;
pub use diff::Side;
pub use edits::{Edit, Edits, Replaced, Scope};
pub use error::GitError;
pub use log::{Commit, CommitDetail};
pub use patch::{Diff, FilePatch, Hunk, Line, LineKind};
pub use repository::Repository;
pub use status::{Change, Head, Kind, Status, Upstream};
