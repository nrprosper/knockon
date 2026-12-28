//! Finds names that would silently stand for something else after a rename.

use std::collections::BTreeSet;
use std::path::PathBuf;

use knockon_engine::{Position, Version};
use knockon_protocol::Location;

use crate::draft::Draft;
use crate::error::Result;
use crate::names::{find_word, name_at};
use crate::project::Project;

type Place = (PathBuf, usize);

pub fn version(draft: &mut Draft<'_>) -> Result<Version> {
    let mut version = Version::default();
    for file in draft.edited_files() {
        let length = draft.text(&file)?.content().len();
        let text = draft.rendered(&file, 0..length)?;
        version.texts.insert(file, text);
    }
    Ok(version)
}

/// Looks up the usages before and after. Every one has to be on both sides.
pub fn compare(
    project: Project<'_>,
    draft: &mut Draft<'_>,
    symbol: &Position,
    edited: &[PathBuf],
    version: &Version,
    (old, new): (&str, &str),
) -> Result<()> {
    let (engine, cancel) = (project.engine, project.cancel);
    let now = Version::default();
    let before = engine.usages_in(&now, std::slice::from_ref(symbol), edited, cancel)?;
    let mut expected = BTreeSet::new();
    let mut start = None;
    for usage in before.into_iter().flatten() {
        let Some(at) = place(draft, None, &usage)? else {
            continue;
        };
        let moved = follow(draft, version, &at, new);
        if (&usage.file, usage.line, usage.column) == (&symbol.file, symbol.line, symbol.column) {
            start = Some(moved.clone());
        }
        expected.insert(moved);
    }
    // The engine can't tell, for example for a name inside a string.
    let Some((file, byte)) = start else {
        return Ok(());
    };
    let text = crate::text::Text::new(version.texts.get(&file).cloned().unwrap_or_default());
    let (line, column) = text.place(byte);
    let symbol = Position { file, line, column };
    let after = engine.usages_in(version, &[symbol], edited, cancel)?;
    let mut actual = BTreeSet::new();
    for usage in after.into_iter().flatten() {
        actual.extend(place(draft, Some(version), &usage)?);
    }
    for (file, byte) in expected.difference(&actual) {
        let location = location(draft, version, file, *byte)?;
        // Aliases and strings aren't names of the symbol itself, so only real ones count.
        if says(draft, version, file, *byte, new)? {
            draft.note(format!("{new} already means something else here"), location);
        }
    }
    for (file, byte) in actual.difference(&expected) {
        let location = location(draft, version, file, *byte)?;
        if says(draft, version, file, *byte, new)? {
            draft.note(format!("{new} would become the renamed {old}"), location);
        }
    }
    Ok(())
}

fn text_in(draft: &mut Draft<'_>, version: &Version, file: &PathBuf) -> Result<String> {
    match version.texts.get(file) {
        Some(text) => Ok(text.clone()),
        None => Ok(draft.text(file)?.content().to_owned()),
    }
}

fn place(
    draft: &mut Draft<'_>,
    version: Option<&Version>,
    usage: &Location,
) -> Result<Option<Place>> {
    let known = version.and_then(|version| version.texts.get(&usage.file));
    let byte = match known {
        Some(text) => crate::text::Text::new(text.clone()).at(usage.line, usage.column),
        None => draft.text(&usage.file)?.at(usage.line, usage.column),
    };
    Ok(byte.map(|byte| (usage.file.clone(), byte)))
}

/// Where the renamed name is in the new text. `{ mail }` can have become `{ email: mail }`.
fn follow(draft: &Draft<'_>, version: &Version, (file, byte): &Place, new: &str) -> Place {
    let at = draft.moved(file, *byte);
    let text = version.texts.get(file).map(String::as_str);
    let edit = draft.edit_at(file, *byte).filter(|edit| *edit != new);
    let inside = edit.and_then(|edit| {
        let is_there = text.is_some_and(|text| text[at..].starts_with(edit));
        find_word(edit, new).filter(|_| is_there)
    });
    (file.clone(), at + inside.unwrap_or(0))
}

fn says(
    draft: &mut Draft<'_>,
    version: &Version,
    file: &PathBuf,
    byte: usize,
    name: &str,
) -> Result<bool> {
    let text = text_in(draft, version, file)?;
    let found = name_at(&text, byte).and_then(|range| text.get(range));
    Ok(found == Some(name))
}

fn location(
    draft: &mut Draft<'_>,
    version: &Version,
    file: &PathBuf,
    byte: usize,
) -> Result<Location> {
    let text = crate::text::Text::new(text_in(draft, version, file)?);
    let (line, column) = text.place(byte);
    Ok(Location {
        file: file.clone(),
        line,
        column,
    })
}
