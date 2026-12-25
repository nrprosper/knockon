//! What the edits mean for a NestJS app.

use std::path::{Path, PathBuf};

use knockon_engine::{EngineError, Version};
use knockon_git::Edits;
use knockon_nest::{Nest, has_nest, read};
use knockon_protocol::{Location, LostRoute, MissingProvider, NestRoute};

use crate::analysis::Compared;
use crate::changes::Change;
use crate::error::ImpactError;
use crate::reach::Explorer;

/// The app before and after the edits.
pub struct Nests {
    /// Nothing when the edits can't have changed how the app is put together.
    before: Option<Nest>,
    pub now: Nest,
}

pub fn paths_of(root: &Path, edits: &Edits) -> Vec<PathBuf> {
    let files = edits.files.iter();
    let paths = files.flat_map(|edit| edit.old_path.iter().chain([&edit.path]));
    paths.map(|path| root.join(path)).collect()
}

/// Whether an edited file says anything to Nest.
pub fn is_edited(edits: &Edits) -> bool {
    let mut texts = edits.files.iter().flat_map(|edit| [&edit.old, &edit.new]);
    texts.any(|text| text.as_ref().is_some_and(|text| has_nest(text)))
}

impl Nests {
    pub fn read(compared: &Compared<'_>, edited: &[PathBuf]) -> Result<Self, ImpactError> {
        let read = |version: &Version| {
            read(
                compared.engine,
                compared.repository,
                version,
                compared.cancel,
            )
        };
        let now = read(compared.now.unwrap_or(&Version::default()))?;
        let had_nest = compared.before.texts.values().any(|text| has_nest(text));
        let matters = had_nest || edited.iter().any(|file| now.files.contains(file));
        let before = matters.then(|| read(compared.before)).transpose()?;
        Ok(Self { before, now })
    }

    pub fn missing(&self) -> Vec<MissingProvider> {
        let before = self.before.as_ref();
        before.map_or_else(Vec::new, |before| self.now.missing_since(before))
    }

    pub fn lost_routes(&self) -> Vec<LostRoute> {
        let before = self.before.as_ref();
        before.map_or_else(Vec::new, |before| self.now.lost_since(before))
    }
}

/// Routes whose handler or guards run the changed code.
pub fn reached<'a>(
    routes: &'a [NestRoute],
    change: &Change,
    seen: &[Location],
    explorer: &mut Explorer<'_>,
) -> Result<Vec<&'a NestRoute>, EngineError> {
    let is_at = |handler: &Location| {
        let is_edited = change.file == handler.file && change.lines.contains(&handler.line);
        let mut seen = seen.iter();
        is_edited || seen.any(|place| (&place.file, place.line) == (&handler.file, handler.line))
    };
    let mut found = Vec::new();
    for route in routes {
        let mut is_reached = is_at(&route.location);
        // Nest calls guards itself, so no code leads from them to the route.
        for guard in route.guards.iter().filter(|_| !is_reached) {
            let Some(guard) = &guard.location else {
                continue;
            };
            let lines = explorer.lines_of(guard)?.unwrap_or_default();
            let mut seen = seen.iter();
            if seen.any(|place| place.file == guard.file && lines.contains(&place.line)) {
                is_reached = true;
                break;
            }
        }
        if is_reached {
            found.push(route);
        }
    }
    Ok(found)
}
