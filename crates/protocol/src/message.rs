use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::ProtocolVersion;

pub type RequestId = u64;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum ClientMessage {
    Hello {
        version: ProtocolVersion,
        client: String,
    },
    Request {
        id: RequestId,
        query: Query,
    },
    Cancel {
        id: RequestId,
    },
    Shutdown,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum Query {
    Status,
    Usages {
        file: PathBuf,
        line: u32,
        column: u32,
    },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum ServerMessage {
    Welcome {
        version: ProtocolVersion,
        pid: u32,
        root: PathBuf,
    },
    Rejected {
        version: ProtocolVersion,
        reason: String,
    },
    Index {
        state: IndexState,
    },
    /// Files or Git's own state changed. Since version 1.1.
    WorkspaceChanged,
    Response {
        id: RequestId,
        response: Response,
    },
    /// Something that only newer versions know. Clients skip it.
    #[serde(other, skip_serializing)]
    Unknown,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(
    tag = "phase",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum IndexState {
    Starting,
    Indexing { done: u32, total: u32 },
    Ready { files: u32, millis: u64 },
    Failed { reason: String },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum Response {
    Status { index: IndexState, clients: u32 },
    Usages(UsagesPage),
    Failed(Failure),
}

/// One part of the answer. More pages follow until `last` is set.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UsagesPage {
    pub locations: Vec<Location>,
    pub total: u32,
    pub last: bool,
}

/// Lines and columns count from 1, and columns count UTF-16 units.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Location {
    pub file: PathBuf,
    pub line: u32,
    pub column: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Failure {
    pub error: ErrorKind,
    pub message: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ErrorKind {
    Cancelled,
    NotReady,
    Engine,
    InvalidRequest,
}
