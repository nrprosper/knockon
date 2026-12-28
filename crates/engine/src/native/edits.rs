//! Reads the changes that the server suggests.

use knockon_protocol::Location;
use serde_json::Value;

use super::answers::{items, number};
use super::uri;
use crate::TextEdit;

pub fn read(found: &Value) -> Vec<TextEdit> {
    let by_file = found["changes"].as_object().into_iter().flatten();
    let by_file = by_file.map(|(file, edits)| (file.as_str(), edits));
    let documents = items(&found["documentChanges"]).filter_map(|document| {
        let file = document["textDocument"]["uri"].as_str()?;
        Some((file, &document["edits"]))
    });
    let mut edits: Vec<_> = by_file
        .chain(documents)
        .flat_map(|(file, edits)| items(edits).filter_map(move |found| edit(file, found)))
        .collect();
    edits.sort_unstable();
    edits.dedup();
    edits
}

fn edit(file: &str, found: &Value) -> Option<TextEdit> {
    let place = |place: &Value| {
        let (line, column) = (number(&place["line"])?, number(&place["character"])?);
        Some((line + 1, column + 1))
    };
    let (line, column) = place(&found["range"]["start"])?;
    let (end_line, end_column) = place(&found["range"]["end"])?;
    Some(TextEdit {
        start: Location {
            file: uri::to_path(file)?,
            line,
            column,
        },
        end_line,
        end_column,
        text: found["newText"].as_str()?.to_owned(),
    })
}
