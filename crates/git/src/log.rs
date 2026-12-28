use crate::diff::{MAX_BYTES, PATCH_OPTIONS};
use crate::repository::text;
use crate::{Diff, GitError, Repository};

const FIELDS: &str = "%H%x1f%h%x1f%aN%x1f%at%x1f%D%x1f%s";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Commit {
    pub hash: String,
    pub short: String,
    pub author: String,
    /// Seconds since 1970.
    pub time: i64,
    /// Branches and tags that point here.
    pub names: Vec<String>,
    pub subject: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CommitDetail {
    pub commit: Commit,
    pub message: String,
    pub diff: Diff,
}

impl Repository {
    /// Reads one page of history, newest first. `from` is a branch or commit, or `HEAD`.
    pub fn log(&self, from: &str, skip: usize, count: usize) -> Result<Vec<Commit>, GitError> {
        let mut command = self.git(["log", "-z", "--decorate=short"]);
        command
            .arg(format!("--format={FIELDS}"))
            .arg(format!("--skip={skip}"))
            .arg(format!("--max-count={count}"))
            .args(["--end-of-options", from, "--"]);
        let output = match self.read(&mut command) {
            Err(GitError::Refused(_)) if self.is_empty() => return Ok(Vec::new()),
            result => result?,
        };
        output
            .split(|byte| *byte == 0)
            .filter(|entry| !entry.is_empty())
            .map(|entry| commit(&text(entry)).ok_or(GitError::Unreadable("log")))
            .collect()
    }

    /// One commit with its message and its changes. Merges are compared with their first parent.
    pub fn show(&self, hash: &str) -> Result<CommitDetail, GitError> {
        let mut command = self.git(["show", "--decorate=short", "-m", "--first-parent"]);
        command
            .arg(format!("--format={FIELDS}%x1f%B%x00"))
            .args(PATCH_OPTIONS)
            .args(["--end-of-options", hash, "--"]);
        let (mut output, is_cut) = self.read_up_to(&mut command, MAX_BYTES)?;
        let end = output
            .iter()
            .position(|byte| *byte == 0)
            .ok_or(GitError::Unreadable("commit"))?;
        let patch = output.split_off(end + 1);
        let head = text(&output[..end]);
        let (fields, message) = split_message(&head).ok_or(GitError::Unreadable("commit"))?;
        Ok(CommitDetail {
            commit: commit(fields).ok_or(GitError::Unreadable("commit"))?,
            message: message.trim_end().to_owned(),
            diff: Diff::parse(patch.trim_ascii_start().to_vec(), is_cut),
        })
    }

    fn is_empty(&self) -> bool {
        self.read(&mut self.git(["rev-parse", "--verify", "--quiet", "HEAD"]))
            .is_ok_and(|output| output.is_empty())
    }
}

fn split_message(head: &str) -> Option<(&str, &str)> {
    let (at, _) = head.match_indices('\x1f').nth(5)?;
    Some((&head[..at], &head[at + 1..]))
}

fn commit(entry: &str) -> Option<Commit> {
    let mut fields = entry.splitn(6, '\x1f').map(str::to_owned);
    Some(Commit {
        hash: fields.next()?,
        short: fields.next()?,
        author: fields.next()?,
        time: fields.next()?.parse().ok()?,
        names: fields
            .next()?
            .split(", ")
            .filter(|name| !name.is_empty())
            .map(|name| name.trim_start_matches("HEAD -> ").to_owned())
            .collect(),
        subject: fields.next()?,
    })
}
