//! Runs the `git` binary and turns its output into types. It never discards work.

mod blame;
mod branch;
mod commit;
mod diff;
mod error;
mod files;
mod log;
mod patch;
mod repository;
mod status;

pub use blame::{Blame, BlameCommit, BlameLine};
pub use branch::{Branch, Place, Tracking};
pub use diff::Side;
pub use error::GitError;
pub use log::{Commit, CommitDetail};
pub use patch::{Diff, FilePatch, Hunk, Line, LineKind};
pub use repository::Repository;
pub use status::{Change, Head, Kind, Status, Upstream};
