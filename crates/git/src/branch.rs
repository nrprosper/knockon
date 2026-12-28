use crate::repository::{path, text};
use crate::{Change, GitError, Kind, Repository};

const FIELDS: &str = "%(refname)%1f%(symref)%1f%(HEAD)%1f%(upstream:short)%1f%(upstream:track,nobracket)%1f%(committerdate:unix)%1f%(contents:subject)";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Branch {
    pub name: String,
    pub place: Place,
    pub is_current: bool,
    pub upstream: Option<String>,
    pub tracking: Tracking,
    /// When its last commit was made, in seconds since 1970.
    pub time: i64,
    pub subject: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place {
    Local,
    Remote,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Tracking {
    pub ahead: u32,
    pub behind: u32,
    /// The upstream branch was deleted.
    pub is_gone: bool,
}

impl Repository {
    /// The current branch, other local ones, then remote ones, each with the newest work first.
    pub fn branches(&self) -> Result<Vec<Branch>, GitError> {
        let mut command = self.git(["for-each-ref", "--sort=-committerdate"]);
        command
            .arg(format!("--format={FIELDS}"))
            .args(["refs/heads", "refs/remotes"]);
        let output = text(&self.read(&mut command)?);
        let mut branches: Vec<_> = output.lines().filter_map(branch).collect();
        branches.sort_by_key(|branch| (branch.place == Place::Remote, !branch.is_current));
        Ok(branches)
    }

    /// The files that would change on disk when switching to a branch.
    pub fn preview_switch(&self, branch: &Branch) -> Result<Vec<Change>, GitError> {
        let mut command = self.git(["diff", "--name-status", "--no-renames", "-z", "HEAD"]);
        let output = self.read(command.args([branch.full_name().as_str(), "--"]))?;
        let mut parts = output.split(|byte| *byte == 0);
        let mut changes = Vec::new();
        while let (Some(letter), Some(name)) = (parts.next(), parts.next()) {
            changes.push(Change {
                path: path(name),
                original: None,
                staged: None,
                unstaged: letter.first().copied().and_then(Kind::from_letter),
                is_conflict: false,
            });
        }
        Ok(changes)
    }

    /// Switches to a branch. Git refuses if that would overwrite uncommitted work.
    pub fn switch(&self, branch: &Branch) -> Result<(), GitError> {
        let mut command = self.git(["switch", "--quiet"]);
        match branch.place {
            Place::Local => command.args(["--no-guess", &branch.name]),
            Place::Remote => command.args(["--track", &branch.name]),
        };
        self.read(&mut command).map(drop)
    }

    /// Creates a branch at the current commit and switches to it. No file changes.
    pub fn create_branch(&self, name: &str) -> Result<(), GitError> {
        let mut command = self.git(["switch", "--quiet", "--create"]);
        self.write(command.arg(name), &[]).map(drop)
    }
}

impl Branch {
    pub fn full_name(&self) -> String {
        match self.place {
            Place::Local => format!("refs/heads/{}", self.name),
            Place::Remote => format!("refs/remotes/{}", self.name),
        }
    }
}

fn branch(line: &str) -> Option<Branch> {
    let fields: Vec<_> = line.splitn(7, '\x1f').collect();
    let [reference, symbolic, head, upstream, track, time, subject] = fields[..] else {
        return None;
    };
    // `origin/HEAD` is only an alias.
    if !symbolic.is_empty() {
        return None;
    }
    let (place, name) = match reference.strip_prefix("refs/heads/") {
        Some(name) => (Place::Local, name),
        None => (Place::Remote, reference.strip_prefix("refs/remotes/")?),
    };
    Some(Branch {
        name: name.to_owned(),
        place,
        is_current: head == "*",
        upstream: Some(upstream.to_owned()).filter(|upstream| !upstream.is_empty()),
        tracking: tracking(track),
        time: time.parse().unwrap_or(0),
        subject: subject.to_owned(),
    })
}

fn tracking(track: &str) -> Tracking {
    let count = |word| {
        track
            .split(", ")
            .find_map(|part| part.strip_prefix(word)?.trim().parse().ok())
            .unwrap_or(0)
    };
    Tracking {
        ahead: count("ahead"),
        behind: count("behind"),
        is_gone: track == "gone",
    }
}
