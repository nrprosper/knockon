use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::Location;

/// What a refactoring would change. Nothing is written until the user agrees and `Apply` is sent.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Plan {
    pub id: u64,
    /// Such as `Rename User to Client`.
    pub title: String,
    /// Every edit, as Git would show it.
    pub patch: String,
    pub files: u32,
    pub notes: Vec<PlanNote>,
}

/// Something that the edits don't take care of.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlanNote {
    pub text: String,
    pub location: Location,
}

/// What was written.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Applied {
    pub title: String,
    pub files: u32,
    /// Where a file or folder was, and where it is now.
    pub moved: Option<(PathBuf, PathBuf)>,
}

/// The parameters of a function as they are written.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Signature {
    pub name: String,
    pub location: Location,
    pub parameters: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NewParameter {
    /// Its place in the old list, from 0. Nothing for a new one.
    pub from: Option<u32>,
    /// Such as `amount: number`.
    pub text: String,
    /// What existing calls pass for a new one.
    pub argument: Option<String>,
}
