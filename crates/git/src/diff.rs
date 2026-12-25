use std::path::Path;

use crate::{Change, Diff, GitError, Kind, Repository};

pub(crate) const MAX_BYTES: u64 = 8 * 1024 * 1024;

pub(crate) const PATCH_OPTIONS: [&str; 7] = [
    "--patch",
    "--unified=3",
    "--find-renames",
    "--no-ext-diff",
    "--no-textconv",
    "--src-prefix=a/",
    "--dst-prefix=b/",
];

/// Which edits of a file to look at.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Staged,
    Unstaged,
}

impl Repository {
    pub fn diff(&self, change: &Change, side: Side) -> Result<Diff, GitError> {
        let mut command = self.git(["diff"]);
        command.args(PATCH_OPTIONS);
        if side == Side::Unstaged && change.unstaged == Some(Kind::Untracked) {
            command.args(["--no-index", "--", "/dev/null"]);
        } else if side == Side::Staged {
            command.args(["--cached", "--"]).args(&change.original);
        } else {
            command.arg("--");
        }
        let (text, is_cut) = self.read_up_to(command.arg(&change.path), MAX_BYTES)?;
        Ok(Diff::parse(text, is_cut))
    }

    /// Adds files to the next commit, exactly as they are now.
    pub fn stage(&self, changes: &[Change]) -> Result<(), GitError> {
        self.with_paths(&["add", "--all"], changes)
    }

    /// Takes files out of the next commit. The files themselves stay as they are.
    pub fn unstage(&self, changes: &[Change]) -> Result<(), GitError> {
        self.with_paths(&["reset", "--quiet"], changes)
    }

    pub fn stage_hunk(&self, diff: &Diff, hunk: usize) -> Result<(), GitError> {
        self.apply(diff, hunk, &["apply", "--cached"])
    }

    pub fn unstage_hunk(&self, diff: &Diff, hunk: usize) -> Result<(), GitError> {
        self.apply(diff, hunk, &["apply", "--cached", "--reverse"])
    }

    fn apply(&self, diff: &Diff, hunk: usize, arguments: &[&str]) -> Result<(), GitError> {
        let patch = diff.single_hunk(hunk)?;
        let mut command = self.git(arguments);
        self.write(command.args(["--whitespace=nowarn", "-"]), &patch)?;
        Ok(())
    }

    fn with_paths(&self, arguments: &[&str], changes: &[Change]) -> Result<(), GitError> {
        let paths = changes
            .iter()
            .flat_map(|change| change.original.iter().chain([&change.path]));
        let input: Vec<u8> = paths.flat_map(|path| terminated(path)).collect();
        if input.is_empty() {
            return Ok(());
        }
        let mut command = self.git(arguments);
        self.write(
            command.args(["--pathspec-from-file=-", "--pathspec-file-nul"]),
            &input,
        )?;
        Ok(())
    }
}

fn terminated(path: &Path) -> impl Iterator<Item = u8> + '_ {
    path.as_os_str()
        .as_encoded_bytes()
        .iter()
        .copied()
        .chain([0])
}
