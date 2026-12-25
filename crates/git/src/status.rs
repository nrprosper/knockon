use std::path::PathBuf;

use crate::repository::{path, text};
use crate::{GitError, Repository};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Status {
    pub head: Head,
    pub changes: Vec<Change>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Head {
    /// `None` when a commit is checked out without a branch.
    pub branch: Option<String>,
    /// `None` before the first commit.
    pub commit: Option<String>,
    pub upstream: Option<Upstream>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Upstream {
    pub name: String,
    pub ahead: u32,
    pub behind: u32,
}

/// One changed file. It can have staged and unstaged edits at the same time.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Change {
    pub path: PathBuf,
    /// The old path of a renamed or copied file.
    pub original: Option<PathBuf>,
    pub staged: Option<Kind>,
    pub unstaged: Option<Kind>,
    pub is_conflict: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Added,
    Modified,
    Deleted,
    Renamed,
    Copied,
    TypeChanged,
    Untracked,
}

impl Kind {
    pub(crate) fn from_letter(letter: u8) -> Option<Self> {
        Some(match letter {
            b'A' => Self::Added,
            b'M' => Self::Modified,
            b'D' => Self::Deleted,
            b'R' => Self::Renamed,
            b'C' => Self::Copied,
            b'T' => Self::TypeChanged,
            _ => return None,
        })
    }
}

impl Repository {
    pub fn status(&self) -> Result<Status, GitError> {
        let output = self.read(&mut self.git([
            "status",
            "--porcelain=v2",
            "--branch",
            "--untracked-files=all",
            "-z",
        ]))?;
        parse(&output).ok_or(GitError::Unreadable("status"))
    }
}

fn parse(output: &[u8]) -> Option<Status> {
    let mut status = Status::default();
    let mut entries = output.split(|byte| *byte == 0);
    while let Some(entry) = entries.next() {
        let Some((kind, rest)) = entry.split_first() else {
            continue;
        };
        let rest = rest.strip_prefix(b" ")?;
        match kind {
            b'#' => read_head(&text(rest), &mut status.head),
            b'1' => status.changes.push(tracked(rest, 7, None)?),
            b'2' => {
                let original = entries.next().map(path);
                status.changes.push(tracked(rest, 8, original)?);
            }
            b'u' => status.changes.push(Change {
                is_conflict: true,
                staged: None,
                unstaged: Some(Kind::Modified),
                ..tracked(rest, 9, None)?
            }),
            b'?' => status.changes.push(Change {
                path: path(rest),
                original: None,
                staged: None,
                unstaged: Some(Kind::Untracked),
                is_conflict: false,
            }),
            _ => {}
        }
    }
    Some(status)
}

fn read_head(line: &str, head: &mut Head) {
    let Some((key, value)) = line.split_once(' ') else {
        return;
    };
    match key {
        "branch.oid" => head.commit = Some(value.to_owned()).filter(|value| value != "(initial)"),
        "branch.head" => head.branch = Some(value.to_owned()).filter(|value| value != "(detached)"),
        "branch.upstream" => {
            head.upstream = Some(Upstream {
                name: value.to_owned(),
                ahead: 0,
                behind: 0,
            });
        }
        "branch.ab" => {
            if let (Some(upstream), Some((ahead, behind))) =
                (&mut head.upstream, value.split_once(' '))
            {
                upstream.ahead = ahead.trim_start_matches('+').parse().unwrap_or(0);
                upstream.behind = behind.trim_start_matches('-').parse().unwrap_or(0);
            }
        }
        _ => {}
    }
}

// The path comes after a fixed number of fields and may contain spaces itself.
fn tracked(entry: &[u8], fields: usize, original: Option<PathBuf>) -> Option<Change> {
    let mut parts = entry.splitn(fields + 1, |byte| *byte == b' ');
    let letters = parts.next()?;
    let name = parts.nth(fields - 1)?;
    Some(Change {
        path: path(name),
        original,
        staged: Kind::from_letter(*letters.first()?),
        unstaged: Kind::from_letter(*letters.get(1)?),
        is_conflict: false,
    })
}
