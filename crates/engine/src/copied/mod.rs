//! Answers about a copy of the project in another folder, without reading it a second time.
//!
//! Most files of a copy are the same. The engine keeps the project, and gets the others with
//! each question, as another version of the code. Paths and lines are those of the copy.

mod answers;
mod places;

use std::collections::HashMap;
use std::ops::Range;
use std::path::{Path, PathBuf};

use knockon_protocol::Location;

use self::places::{Lines, keys};
use crate::{Cancel, CodeEngine, Declaration, EngineError, Position, Version};

/// A file that is different in the copy.
#[derive(Clone, Debug)]
pub struct Edited {
    /// Counts from the root, like all files of a repository.
    pub path: PathBuf,
    /// Its text in the copy, or nothing when it isn't there.
    pub text: Option<String>,
    /// Lines of the project, and the lines of the copy that took their place.
    pub replaced: Vec<(Range<u32>, Range<u32>)>,
}

/// The engine of a project, as if it had read a copy of the project.
pub struct Copied<'a> {
    engine: &'a dyn CodeEngine,
    project: PathBuf,
    copy: PathBuf,
    /// The copy, told by how it differs from the project. Paths are those of the project.
    version: Version,
    lines: HashMap<PathBuf, Lines>,
}

impl<'a> Copied<'a> {
    pub fn new(
        engine: &'a dyn CodeEngine,
        project: &Path,
        copy: &Path,
        edited: Vec<Edited>,
    ) -> Self {
        let mut version = Version::default();
        let mut lines = HashMap::new();
        for file in edited {
            let path = project.join(&file.path);
            match file.text {
                Some(text) => drop(version.texts.insert(path.clone(), text)),
                None => version.missing.push(path.clone()),
            }
            lines.insert(path, Lines(file.replaced));
        }
        Self {
            engine,
            project: project.to_owned(),
            copy: copy.to_owned(),
            version,
            lines,
        }
    }

    fn is_the_same(&self) -> bool {
        self.version == Version::default()
    }

    /// Installed packages are shared, so they stay where they are.
    fn to_project(&self, file: &Path) -> PathBuf {
        let inside = file.strip_prefix(&self.copy);
        inside.map_or_else(|_| file.to_owned(), |inside| self.project.join(inside))
    }

    fn to_copy(&self, file: &Path) -> PathBuf {
        let inside = file.strip_prefix(&self.project).ok();
        let inside = inside.filter(|inside| inside.iter().all(|part| part != "node_modules"));
        inside.map_or_else(|| file.to_owned(), |inside| self.copy.join(inside))
    }

    fn all_to_project(&self, files: &[PathBuf]) -> Vec<PathBuf> {
        files.iter().map(|file| self.to_project(file)).collect()
    }

    /// The same place, for questions about a version.
    fn with_project_path(&self, place: &Position) -> Position {
        Position {
            file: self.to_project(&place.file),
            ..place.clone()
        }
    }

    /// Tells a version of the copy by how it differs from the project.
    fn version(&self, of_copy: &Version) -> Version {
        let mut version = self.version.clone();
        for (file, text) in &of_copy.texts {
            let file = self.to_project(file);
            version.missing.retain(|missing| *missing != file);
            version.texts.insert(file, text.clone());
        }
        for file in &of_copy.missing {
            let file = self.to_project(file);
            version.texts.remove(&file);
            if !version.missing.contains(&file) {
                version.missing.push(file);
            }
        }
        // What the project already holds costs time and changes nothing.
        version.texts.retain(|file, text| {
            std::fs::read(file).map_or(true, |known| String::from_utf8_lossy(&known) != *text)
        });
        version.missing.retain(|file| file.exists());
        version
    }

    fn declared_in_copy(
        &self,
        file: &Path,
        cancel: &Cancel,
    ) -> Result<Vec<Declaration>, EngineError> {
        if self.version.missing.iter().any(|missing| missing == file) {
            return Ok(Vec::new());
        }
        match self.version.texts.get(file) {
            Some(text) => {
                let found = self.engine.declarations_in(&[(file, text)], cancel)?;
                Ok(found.into_iter().next().unwrap_or_default())
            }
            None => self.engine.declarations(file, cancel),
        }
    }

    /// Where the project has the same code, or nothing when only the copy has it.
    fn in_project(
        &self,
        place: &Position,
        cancel: &Cancel,
    ) -> Result<Option<Position>, EngineError> {
        let mut place = self.with_project_path(place);
        let Some(lines) = self.lines.get(&place.file) else {
            return Ok(Some(place));
        };
        if !place.file.exists() {
            return Ok(None);
        }
        if let Some(line) = lines.back(place.line) {
            place.line = line;
            return Ok(Some(place));
        }
        let copied = self.declared_in_copy(&place.file, cancel)?;
        let original = self.engine.declarations(&place.file, cancel)?;
        let found = same_symbol(&copied, &original, (place.line, place.column));
        Ok(found.map(|(line, column)| Position {
            line,
            column,
            ..place
        }))
    }

    /// Where the copy has the same code, or nothing when it is gone or different there.
    fn in_copy(&self, place: &Location) -> Option<Location> {
        let line = match self.lines.get(&place.file) {
            Some(_) if !self.version.texts.contains_key(&place.file) => return None,
            Some(lines) => lines.forward(place.line)?,
            None => place.line,
        };
        Some(Location {
            file: self.to_copy(&place.file),
            line,
            column: place.column,
        })
    }

    /// The same, but a symbol is also found when the line of its name was edited.
    fn symbol_in_copy(
        &self,
        place: &Location,
        cancel: &Cancel,
    ) -> Result<Option<Location>, EngineError> {
        if let Some(found) = self.in_copy(place) {
            return Ok(Some(found));
        }
        if !self.version.texts.contains_key(&place.file) {
            return Ok(None);
        }
        let original = self.engine.declarations(&place.file, cancel)?;
        let copied = self.declared_in_copy(&place.file, cancel)?;
        let found = same_symbol(&original, &copied, (place.line, place.column));
        Ok(found.map(|(line, column)| Location {
            file: self.to_copy(&place.file),
            line,
            column,
        }))
    }
}

/// Finds a symbol of one version of a file in another one, by its name and what it is in.
fn same_symbol(from: &[Declaration], to: &[Declaration], place: (u32, u32)) -> Option<(u32, u32)> {
    let at = |found: &Declaration| (found.symbol.line, found.symbol.column);
    let index = from.iter().position(|found| at(found) == place)?;
    let key = &keys(from)[index];
    let found = keys(to).iter().position(|known| known == key)?;
    Some(at(&to[found]))
}
