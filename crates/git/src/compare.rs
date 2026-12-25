use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use crate::diff::MAX_BYTES;
use crate::edits::replaced_lines;
use crate::repository::path;
use crate::{Diff, GitError, Replaced, Repository};

/// A file that isn't the same in two folders of one repository.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Difference {
    pub path: PathBuf,
    /// Its text in the other folder, or nothing when it isn't there.
    pub text: Option<String>,
    /// The lines of the other folder that took the place of ours.
    pub replaced: Vec<Replaced>,
}

impl Repository {
    /// Whether another folder is a worktree of the same repository.
    pub fn is_related(&self, other: &Self) -> Result<bool, GitError> {
        Ok(self.git_directories()?.last() == other.git_directories()?.last())
    }

    /// How the files of another worktree differ from the files here, whatever is committed.
    pub fn differences(
        &self,
        other: &Self,
        wants: &dyn Fn(&Path) -> bool,
    ) -> Result<Vec<Difference>, GitError> {
        let Some(base) = other.resolve("HEAD^{commit}") else {
            return Err(GitError::Refused("There is no commit yet".to_owned()));
        };
        let (ours, theirs) = (self.touched_since(&base)?, other.touched_since(&base)?);
        let mut patch = other.git(["diff", "--no-renames", "--no-ext-diff", "--no-textconv"]);
        patch.args(["--unified=0", "--src-prefix=a/", "--dst-prefix=b/", &base]);
        let (patch, _) = other.read_up_to(&mut patch, MAX_BYTES)?;
        let mut known = replaced_lines(&Diff::parse(patch, false));

        let mut found = Vec::new();
        for path in ours.union(&theirs).filter(|path| wants(path)) {
            let (our_text, text) = (self.on_disk(path), other.on_disk(path));
            if our_text == text {
                continue;
            }
            let replaced = match (&our_text, &text) {
                (_, None) => Vec::new(),
                (None, Some(text)) => vec![Replaced::all_new(text)],
                // Our file is the one that the patch starts from.
                (Some(_), Some(_)) if !ours.contains(path) => {
                    known.remove(path).unwrap_or_default()
                }
                (Some(_), Some(_)) => {
                    self.lines_between(&self.root().join(path), &other.root().join(path))?
                }
            };
            found.push(Difference {
                path: path.clone(),
                text,
                replaced,
            });
        }
        Ok(found)
    }

    fn touched_since(&self, commit: &str) -> Result<BTreeSet<PathBuf>, GitError> {
        let mut command = self.git(["diff", "--no-renames", "--no-ext-diff", "--name-only", "-z"]);
        let names = self.read(command.args([commit, "--"]))?;
        let names = names.split(|byte| *byte == 0);
        let mut touched: BTreeSet<_> = names.filter(|name| !name.is_empty()).map(path).collect();
        touched.extend(self.untracked()?);
        Ok(touched)
    }

    fn lines_between(&self, ours: &Path, theirs: &Path) -> Result<Vec<Replaced>, GitError> {
        let mut command = self.git(["diff", "--no-index", "--no-ext-diff", "--no-textconv"]);
        command.args(["--unified=0", "--src-prefix=a/", "--dst-prefix=b/", "--"]);
        let (patch, _) = self.read_up_to(command.args([ours, theirs]), MAX_BYTES)?;
        let found = replaced_lines(&Diff::parse(patch, false));
        Ok(found.into_values().next().unwrap_or_default())
    }
}
