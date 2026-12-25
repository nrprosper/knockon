//! Messages shared by the daemon and its clients.

mod endpoint;
mod frame;
mod impact;
mod message;
mod version;

pub use endpoint::Endpoint;
pub use frame::{FrameDecoder, FrameError, MAX_FRAME_BYTES, encode};
pub use impact::{
    AffectedTest, ChangedSymbol, EditKind, ImpactPage, ImpactScope, NewProblem, Usage,
};
pub use message::{
    ClientMessage, Confirmation, ErrorKind, Failure, IndexState, Location, OutlineSymbol, Problem,
    ProblemsPage, Query, RequestId, Response, ServerMessage, Symbol, SymbolKind, UsagesPage,
};
pub use version::{PROTOCOL_VERSION, ProtocolVersion};
