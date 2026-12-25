//! Talks to a coding agent through the Agent Client Protocol.

mod permission;
mod session;
mod story;

pub use permission::{Choice, Permission, is_harmless};
pub use session::{Event, Order, Setup, run};
pub use story::{Entry, State, Step, Story, Touched};
