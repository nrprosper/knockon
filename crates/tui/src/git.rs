use std::path::PathBuf;

use knockon_git::{
    Blame, Branch, Change, Commit, CommitDetail, Diff, GitError, Repository, Side, Status,
};

pub const LOG_PAGE: usize = 200;

/// Something to read from Git. A newer request replaces an older one of the same kind.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Look {
    Status,
    Diff(Change, Side),
    Log { skip: usize },
    BranchLog(String),
    Commit(String),
    Branches,
    Blame(PathBuf, Option<String>),
}

#[derive(Debug)]
pub enum Loaded {
    Status(Result<Status, GitError>),
    Diff(Change, Side, Result<Diff, GitError>),
    Log(usize, Result<Vec<Commit>, GitError>),
    BranchLog(String, Result<Vec<Commit>, GitError>),
    Commit(String, Result<CommitDetail, GitError>),
    Branches(Result<Vec<Branch>, GitError>),
    Blame(PathBuf, Option<String>, Result<Blame, GitError>),
}

/// Something that changes the repository.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Action {
    Stage(Vec<Change>),
    Unstage(Vec<Change>),
    StageHunk(Box<Diff>, usize),
    UnstageHunk(Box<Diff>, usize),
    Commit(String),
    PreviewSwitch(Branch),
    Switch(Branch),
    CreateBranch(String),
}

#[derive(Debug)]
pub enum Finished {
    Staged,
    Committed(String),
    Previewed(Branch, Vec<Change>),
    Switched(String),
    Failed(Action, GitError),
}

impl Look {
    pub const LANES: usize = 7;

    pub fn lane(&self) -> usize {
        match self {
            Self::Status => 0,
            Self::Diff(..) => 1,
            Self::Log { .. } => 2,
            Self::BranchLog(_) => 3,
            Self::Commit(_) => 4,
            Self::Branches => 5,
            Self::Blame(..) => 6,
        }
    }
}

impl Loaded {
    pub fn from(repository: &Repository, look: Look) -> Self {
        match look {
            Look::Status => Self::Status(repository.status()),
            Look::Diff(change, side) => {
                let diff = repository.diff(&change, side);
                Self::Diff(change, side, diff)
            }
            Look::Log { skip } => Self::Log(skip, repository.log("HEAD", skip, LOG_PAGE)),
            Look::BranchLog(name) => {
                let commits = repository.log(&name, 0, LOG_PAGE);
                Self::BranchLog(name, commits)
            }
            Look::Commit(hash) => {
                let detail = repository.show(&hash);
                Self::Commit(hash, detail)
            }
            Look::Branches => Self::Branches(repository.branches()),
            Look::Blame(file, commit) => {
                let blame = repository.blame(&file, commit.as_deref());
                Self::Blame(file, commit, blame)
            }
        }
    }
}

impl Finished {
    pub fn from(repository: &Repository, action: Action) -> Self {
        let result = match &action {
            Action::Stage(changes) => repository.stage(changes).map(|()| Self::Staged),
            Action::Unstage(changes) => repository.unstage(changes).map(|()| Self::Staged),
            Action::StageHunk(diff, hunk) => {
                repository.stage_hunk(diff, *hunk).map(|()| Self::Staged)
            }
            Action::UnstageHunk(diff, hunk) => {
                repository.unstage_hunk(diff, *hunk).map(|()| Self::Staged)
            }
            Action::Commit(message) => repository.commit(message).map(Self::Committed),
            Action::PreviewSwitch(branch) => repository
                .preview_switch(branch)
                .map(|changes| Self::Previewed(branch.clone(), changes)),
            Action::Switch(branch) => repository
                .switch(branch)
                .map(|()| Self::Switched(branch.name.clone())),
            Action::CreateBranch(name) => repository
                .create_branch(name)
                .map(|()| Self::Switched(name.clone())),
        };
        result.unwrap_or_else(|error| Self::Failed(action, error))
    }
}
