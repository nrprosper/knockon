//! Finds out what edited code reaches and breaks.

mod analysis;
mod changes;
mod error;
mod files;
mod imports;
mod lines;
mod nest;
mod packages;
mod plan;
mod problems;
mod reach;
mod read;
mod requests;
mod source;
mod versions;

pub use analysis::analyse;
pub use error::ImpactError;
pub use plan::{Planned, check_plan};
