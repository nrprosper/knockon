//! Talks to a coding agent through the Agent Client Protocol.

mod mode;
mod permission;
mod session;
mod story;

pub use mode::{Mode, Modes};
pub use permission::{Choice, Permission, is_harmless, is_our_tool};
pub use session::{Event, Order, Setup, run};
pub use story::{Entry, State, Step, Story, Touched};
