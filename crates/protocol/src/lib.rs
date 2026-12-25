//! Messages shared by the daemon and its clients.

mod endpoint;
mod frame;
mod impact;
mod message;
mod nest;
mod refactor;
mod version;

pub use endpoint::Endpoint;
pub use frame::{FrameDecoder, FrameError, MAX_FRAME_BYTES, encode};
pub use impact::{
    AffectedRoute, AffectedTest, ChangedSymbol, EditKind, ImpactPage, ImpactScope, LostRoute,
    NewProblem, Usage,
};
pub use message::{
    ClientMessage, Confirmation, ErrorKind, Failure, IndexState, Location, OutlineSymbol, Problem,
    ProblemsPage, Query, RequestId, Response, ServerMessage, Symbol, SymbolKind, UsagesPage,
};
pub use nest::{
    GuardLevel, MissingProvider, NestGuard, NestModule, NestName, NestPage, NestProvider, NestRoute,
};
pub use refactor::{Applied, NewParameter, Plan, PlanNote, Signature};
pub use version::{PROTOCOL_VERSION, ProtocolVersion};
