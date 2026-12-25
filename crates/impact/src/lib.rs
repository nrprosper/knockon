//! Finds out what edited code reaches and breaks.

mod analysis;
mod changes;
mod error;
mod files;
mod imports;
mod lines;
mod packages;
mod problems;
mod reach;
mod read;
mod source;
mod versions;

pub use analysis::analyse;
pub use error::ImpactError;
