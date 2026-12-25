use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::{
    Applied, ImpactPage, ImpactScope, NestPage, NewParameter, Plan, ProtocolVersion, Signature,
};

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
    /// Where the symbol is declared. Since version 1.2, like all below.
    Definition {
        file: PathBuf,
        line: u32,
        column: u32,
    },
    /// The classes and methods that implement an interface or its member.
    Implementations {
        file: PathBuf,
        line: u32,
        column: u32,
    },
    /// The type and documentation of a symbol.
    Describe {
        file: PathBuf,
        line: u32,
        column: u32,
    },
    /// Symbols of the whole project whose name fits the text.
    Symbols {
        text: String,
    },
    /// Everything that one file declares.
    Outline {
        file: PathBuf,
    },
    /// Type and syntax errors in some files.
    Problems {
        files: Vec<PathBuf>,
    },
    /// Errors in the whole project. This can take a while and a lot of memory.
    AllProblems,
    /// Checks files again with the project's own TypeScript. The user has to allow it first.
    Confirm {
        files: Vec<PathBuf>,
    },
    /// Whether the project's own TypeScript may run.
    Trust,
    SetTrust {
        is_allowed: bool,
    },
    /// What the edited symbols reach, and what they break. Since version 1.3.
    Impact {
        scope: ImpactScope,
    },
    /// The modules, providers and routes of a NestJS project. Since version 1.4.
    Nest,
    /// Plans another name for a symbol. Since version 1.5, like all below. The answer is a plan,
    /// and then pages about what it would break.
    Rename {
        file: PathBuf,
        line: u32,
        column: u32,
        name: String,
    },
    /// Plans another place for a file or folder.
    Move {
        from: PathBuf,
        to: PathBuf,
    },
    /// The parameters of a function, method or constructor.
    Signature {
        file: PathBuf,
        line: u32,
        column: u32,
    },
    /// Plans other parameters, and fitting arguments in every call.
    ChangeSignature {
        file: PathBuf,
        line: u32,
        column: u32,
        parameters: Vec<NewParameter>,
    },
    /// Plans to take back the last refactoring.
    Undo,
    /// Writes a plan. The user has to confirm it first.
    Apply {
        plan: u64,
    },
    /// Answers once every edit made before it is known. Since version 1.6.
    Sync,
    /// A question about another worktree of the same repository. Paths in the question and the
    /// answer are those of the copy. Since version 1.7.
    InCopy {
        copy: PathBuf,
        query: Box<Query>,
    },
    #[serde(other, skip_serializing)]
    Unknown,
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
    Status {
        index: IndexState,
        clients: u32,
    },
    Usages(UsagesPage),
    Places {
        locations: Vec<Location>,
    },
    Description {
        text: Option<String>,
    },
    Symbols {
        symbols: Vec<Symbol>,
        /// More symbols fit, but only the best are listed.
        is_partial: bool,
    },
    Outline {
        symbols: Vec<OutlineSymbol>,
    },
    Problems(ProblemsPage),
    Confirmed(Confirmation),
    Trust {
        /// The project's version, or nothing when it is the engine that knockon uses.
        typescript: Option<String>,
        /// Nothing until the user has been asked.
        is_allowed: Option<bool>,
    },
    Impact(Box<ImpactPage>),
    Nest(NestPage),
    Plan(Plan),
    Signature(Signature),
    Applied(Applied),
    Synced,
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

/// The errors found in one more part of the project. `last` marks the end.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProblemsPage {
    pub problems: Vec<Problem>,
    pub checked: u32,
    pub total: u32,
    pub last: bool,
}

/// What the project's own TypeScript says about some files.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Confirmation {
    pub typescript: String,
    /// The files that it could check.
    pub files: Vec<PathBuf>,
    pub problems: Vec<Problem>,
    /// Why some files couldn't be checked.
    pub reason: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Problem {
    pub start: Location,
    pub end_line: u32,
    pub end_column: u32,
    /// The number in `TS2322`.
    pub code: u32,
    pub message: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Symbol {
    pub name: String,
    pub kind: SymbolKind,
    /// The class or module that it belongs to.
    pub container: Option<String>,
    pub location: Location,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OutlineSymbol {
    pub name: String,
    pub kind: SymbolKind,
    pub line: u32,
    pub column: u32,
    /// How many symbols it is nested in.
    pub depth: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SymbolKind {
    Class,
    Interface,
    Type,
    Enum,
    Function,
    Method,
    Property,
    Variable,
    Module,
    #[serde(other)]
    Other,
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
    /// The user hasn't allowed this. Since version 1.2.
    NotAllowed,
    /// The copy is set up in another way than the project, so ask a daemon of its own.
    /// Since version 1.7.
    NeedsOwnEngine,
}
