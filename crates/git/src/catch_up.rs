use std::path::PathBuf;

use crate::repository::{path, text};
use crate::{Copy, GitError, Repository};

const MESSAGE: &str = "Where the work in this copy starts";

/// What to do when the project and the copy changed the same lines.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Conflicts {
    /// Leave the copy as it is.
    Refuse,
    /// Write both versions into the files, between Git's marks.
    Mark,
}

impl Copy {
    /// Brings what the project has now into the copy, next to the work that was done there.
    /// Work that the project has too is no longer a difference.
    ///
    /// Returns the files with conflicts. Nobody may write into the copy meanwhile.
    pub fn catch_up(&mut self, conflicts: Conflicts) -> Result<Vec<PathBuf>, GitError> {
        let project = self.original.whole_tree(&[])?;
        if project == self.copy.tree_of(&self.base)? {
            return Ok(Vec::new());
        }
        let project = self.original.keep_tree(&project, &self.base)?;
        let work = self.copy.whole_tree(&self.shared)?;
        let work = self.copy.keep_tree(&work, &self.base)?;

        let mut merge = self
            .copy
            .git(["merge-tree", "--write-tree", "-z", "--name-only"]);
        merge.arg("--no-messages");
        merge.arg(format!("--merge-base={}", self.base));
        let merged = self.copy.read(merge.args([&project, &work]))?;
        let mut merged = merged.split(|byte| *byte == 0).filter(|it| !it.is_empty());
        let tree = merged
            .next()
            .ok_or(GitError::Unreadable("merge"))
            .map(text)?;
        let clashes: Vec<_> = merged.map(path).collect();
        if !clashes.is_empty() && conflicts == Conflicts::Refuse {
            return Ok(clashes);
        }

        // From the work to the merge, and Git only touches files that are different.
        self.stage_everything()?;
        let mut command = self.copy.git(["read-tree", "-m", "-u"]);
        self.copy.read(command.args([&work, &tree]))?;
        self.base = project;
        self.gather()?;
        Ok(clashes)
    }

    /// Compares the copy with what the project has now, and changes no file in it.
    pub fn start_from_project(&mut self) -> Result<(), GitError> {
        let project = self.original.whole_tree(&[])?;
        self.base = self.original.keep_tree(&project, &self.base)?;
        self.gather()
    }
}

impl Repository {
    fn tree_of(&self, commit: &str) -> Result<String, GitError> {
        let mut command = self.git(["rev-parse", "--verify"]);
        let tree = self.read(command.arg(format!("{commit}^{{tree}}")))?;
        Ok(text(&tree).trim().to_owned())
    }

    /// Gives a tree a commit that is on no branch.
    fn keep_tree(&self, tree: &str, parent: &str) -> Result<String, GitError> {
        let mut command = self.git(["-c", "user.name=knockon", "-c"]);
        command.args([
            "user.email=knockon@localhost",
            "commit-tree",
            "--no-gpg-sign",
        ]);
        let commit = self.read(command.args(["-p", parent, "-m", MESSAGE, tree]))?;
        Ok(text(&commit).trim().to_owned())
    }
}
