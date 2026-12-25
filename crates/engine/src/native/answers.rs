//! Reads the values that most of the server's answers share.

use knockon_protocol::Location;
use serde_json::Value;

use super::uri;

pub fn locations(found: &Value) -> Vec<Location> {
    let mut locations: Vec<_> = items(found).filter_map(location).collect();
    locations.sort_unstable();
    locations.dedup();
    locations
}

pub fn location(found: &Value) -> Option<Location> {
    let start = &found["range"]["start"];
    Some(Location {
        file: uri::to_path(found["uri"].as_str()?)?,
        line: number(&start["line"])? + 1,
        column: number(&start["character"])? + 1,
    })
}

pub fn items(found: &Value) -> impl Iterator<Item = &Value> {
    found.as_array().into_iter().flatten()
}

pub fn number(found: &Value) -> Option<u32> {
    u32::try_from(found.as_u64()?).ok()
}
