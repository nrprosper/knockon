use std::path::PathBuf;
use std::sync::Arc;

use knockon_git::{
    Blame, Branch, Change, Commit, CommitDetail, Diff, GitError, Repository, Side, Status,
};

use knockon_run::{Package, Plan, Test, plan_tests, read_packages};

use crate::code::{Source, read_lines};
use crate::fuzzy::{self, Match};

const MATCHES: usize = 500;
pub const LOG_PAGE: usize = 200;

/// Something to read from Git or from disk. A newer request replaces an older one of the same kind.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Look {
    Status,
    Diff(Change, Side),
    Log {
        skip: usize,
    },
    BranchLog(String),
    Commit(String),
    Branches,
    Blame(PathBuf, Option<String>),
    Files,
    /// The files that fit what was typed.
    Match(Arc<Files>, String),
    Source(PathBuf),
    /// The text of each place in a list.
    Lines(Vec<(PathBuf, u32)>),
    /// The scripts of every package.
    Packages,
    /// How to run some tests.
    Tests(Vec<Test>),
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
    Files(Result<Files, GitError>),
    Match(Arc<Files>, String, Vec<Match>),
    Source(PathBuf, Result<Source, String>),
    Lines(Vec<(PathBuf, u32)>, Vec<String>),
    Packages(Result<Vec<Package>, GitError>),
    Tests(Plan),
}

/// Every file of the project.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Files {
    pub paths: Vec<PathBuf>,
    /// The same files as text, which is what people type.
    pub names: Vec<String>,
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
    pub const LANES: usize = 13;

    pub fn lane(&self) -> usize {
        match self {
            Self::Status => 0,
            Self::Diff(..) => 1,
            Self::Log { .. } => 2,
            Self::BranchLog(_) => 3,
            Self::Commit(_) => 4,
            Self::Branches => 5,
            Self::Blame(..) => 6,
            Self::Files => 7,
            Self::Match(..) => 8,
            Self::Source(_) => 9,
            Self::Lines(_) => 10,
            Self::Packages => 11,
            Self::Tests(_) => 12,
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
            Look::Files => Self::Files(repository.files().map(|paths| {
                let names = paths.iter().map(|path| path.to_string_lossy().into_owned());
                Files {
                    names: names.collect(),
                    paths,
                }
            })),
            Look::Match(files, text) => {
                let found = fuzzy::find(&files.names, &text, MATCHES);
                Self::Match(files, text, found)
            }
            Look::Source(file) => {
                let source = Source::read(&file).map_err(|error| error.to_string());
                Self::Source(file, source)
            }
            Look::Lines(places) => {
                let lines = read_lines(&places);
                Self::Lines(places, lines)
            }
            Look::Packages => {
                let files = repository.files();
                Self::Packages(files.map(|files| read_packages(repository.root(), &files)))
            }
            Look::Tests(tests) => Self::Tests(plan_tests(repository.root(), &tests)),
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
