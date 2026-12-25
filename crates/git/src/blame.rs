use std::collections::HashMap;
use std::path::Path;

use crate::repository::text;
use crate::{GitError, Repository};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Blame {
    pub commits: Vec<BlameCommit>,
    pub lines: Vec<BlameLine>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BlameCommit {
    pub hash: String,
    pub author: String,
    /// Seconds since 1970.
    pub time: i64,
    pub subject: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BlameLine {
    /// Index into `Blame::commits`.
    pub commit: usize,
    pub text: Vec<u8>,
}

impl BlameCommit {
    /// True for lines that were edited but not committed yet.
    pub fn is_uncommitted(&self) -> bool {
        self.hash.bytes().all(|byte| byte == b'0')
    }
}

impl Repository {
    /// Says who last changed each line, in the working tree or in the given commit.
    pub fn blame(&self, file: &Path, commit: Option<&str>) -> Result<Blame, GitError> {
        let mut command = self.git(["blame", "--porcelain"]);
        command.args(commit).arg("--").arg(file);
        parse(&self.read(&mut command)?).ok_or(GitError::Unreadable("blame"))
    }
}

fn parse(output: &[u8]) -> Option<Blame> {
    let mut blame = Blame::default();
    let mut known: HashMap<String, usize> = HashMap::new();
    let mut lines = output.split(|byte| *byte == b'\n');
    while let Some(header) = lines.next().filter(|line| !line.is_empty()) {
        let hash = text(header.split(|byte| *byte == b' ').next()?);
        let index = *known.entry(hash).or_insert_with_key(|hash| {
            blame.commits.push(BlameCommit {
                hash: hash.clone(),
                ..BlameCommit::default()
            });
            blame.commits.len() - 1
        });
        loop {
            let line = lines.next()?;
            if let Some(content) = line.strip_prefix(b"\t") {
                blame.lines.push(BlameLine {
                    commit: index,
                    text: content.to_vec(),
                });
                break;
            }
            let line = text(line);
            let (key, value) = line.split_once(' ').unwrap_or((&line, ""));
            let commit = &mut blame.commits[index];
            match key {
                "author" => value.clone_into(&mut commit.author),
                "author-time" => commit.time = value.parse().unwrap_or(0),
                "summary" => value.clone_into(&mut commit.subject),
                _ => {}
            }
        }
    }
    Some(blame)
}
