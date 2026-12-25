use std::path::{Path, PathBuf};
use std::sync::Arc;

use knockon_engine::{Cancel, CodeEngine, Position, Syntax, Version, is_skipped};
use knockon_git::Repository;
use knockon_protocol::Location;

use crate::error::{Result, refuse};

const CODE: [&str; 8] = ["ts", "tsx", "mts", "cts", "js", "jsx", "mjs", "cjs"];

/// Everything that a refactoring asks.
#[derive(Clone, Copy)]
pub struct Project<'a> {
    pub engine: &'a dyn CodeEngine,
    pub repository: &'a Repository,
    pub cancel: &'a Cancel,
}

impl Project<'_> {
    pub fn root(&self) -> &Path {
        self.repository.root()
    }

    /// Dependencies and build output are never changed.
    pub fn owns(&self, file: &Path) -> bool {
        let Ok(inside) = file.strip_prefix(self.root()) else {
            return false;
        };
        !inside.iter().any(|part| {
            let part = part.to_string_lossy();
            part == ".." || is_skipped(&part)
        })
    }

    /// A path as the user knows it.
    pub fn short<'a>(&self, file: &'a Path) -> std::path::Display<'a> {
        file.strip_prefix(self.root()).unwrap_or(file).display()
    }

    pub fn syntax(&self, file: &Path) -> Result<Arc<Syntax>> {
        let files = [file.to_owned()];
        let found = self
            .engine
            .syntax(&Version::default(), &files, self.cancel)?;
        match found.into_iter().next().flatten() {
            Some(syntax) => Ok(syntax),
            None => refuse(format!("{} can't be read", self.short(file))),
        }
    }
}

pub fn is_code(file: &Path) -> bool {
    let extension = file.extension().and_then(|extension| extension.to_str());
    extension.is_some_and(|extension| CODE.contains(&extension))
}

/// Adds more files to a list that keeps its order.
pub fn add_new(files: &mut Vec<PathBuf>, more: impl IntoIterator<Item = PathBuf>) {
    let mut seen: std::collections::HashSet<_> = files.iter().cloned().collect();
    files.extend(more.into_iter().filter(|file| seen.insert(file.clone())));
}

pub fn position(place: &Location) -> Position {
    Position {
        file: place.file.clone(),
        line: place.line,
        column: place.column,
    }
}
