//! Messages shared by the daemon and its clients.

mod endpoint;
mod frame;
mod message;
mod version;

pub use endpoint::Endpoint;
pub use frame::{FrameDecoder, FrameError, MAX_FRAME_BYTES, encode};
pub use message::{
    ClientMessage, ErrorKind, Failure, IndexState, Location, Query, RequestId, Response,
    ServerMessage, UsagesPage,
};
pub use version::{PROTOCOL_VERSION, ProtocolVersion};
