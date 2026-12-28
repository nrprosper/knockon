use serde::{Deserialize, Serialize};

use crate::{Location, MissingProvider, Problem, SymbolKind};

/// Which edits to look at.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ImpactScope {
    /// Everything since the last commit.
    #[default]
    Uncommitted,
    /// Only what the next commit would hold.
    Staged,
    /// Everything since the branch left the main one.
    Branch,
}

/// What was found since the page before. Lists add up, and `last` marks the end.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ImpactPage {
    /// What the edits are compared with, in words.
    pub base: String,
    pub changes: Vec<ChangedSymbol>,
    pub usages: Vec<Usage>,
    pub tests: Vec<AffectedTest>,
    pub problems: Vec<NewProblem>,
    /// NestJS routes that run a changed symbol. Since version 1.4, like the two below.
    pub routes: Vec<AffectedRoute>,
    /// What Nest could create before the edits, and can't any more.
    pub missing: Vec<MissingProvider>,
    pub lost_routes: Vec<LostRoute>,
    pub done: u32,
    pub total: u32,
    /// Edited files that hold no code.
    pub skipped: u32,
    /// The change reaches further than was followed.
    pub is_partial: bool,
    /// Edited packages that others only see as they were last built.
    pub unseen_packages: Vec<String>,
    pub last: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChangedSymbol {
    pub id: u32,
    pub name: String,
    pub container: Option<String>,
    pub kind: SymbolKind,
    pub edit: EditKind,
    /// Where it is, or where it was when it is gone.
    pub location: Location,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum EditKind {
    Added,
    Changed,
    Removed,
}

/// Code that uses a changed symbol directly. Imports don't count.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Usage {
    pub change: u32,
    pub location: Location,
}

/// A test that runs a changed symbol, directly or through other code.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AffectedTest {
    /// Nothing when the test itself was edited.
    pub change: Option<u32>,
    pub name: String,
    pub location: Location,
}

/// A route whose answer can be different now.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AffectedRoute {
    pub change: u32,
    pub method: String,
    pub path: String,
    pub handler: String,
    pub location: Location,
}

/// A route that is gone, or that lost some of its guards.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LostRoute {
    pub method: String,
    pub path: String,
    pub handler: String,
    /// Where the handler is, or where it was.
    pub location: Location,
    /// Empty when the whole route is gone.
    pub guards: Vec<String>,
}

/// An error that wasn't there before the edits.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NewProblem {
    pub problem: Problem,
    /// The changes that most likely caused it. Empty when that isn't clear.
    pub changes: Vec<u32>,
}
