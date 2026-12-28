//! Reads the syntax of files, and remembers it while their text stays the same.

use std::collections::HashMap;
use std::fs;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread;

use serde_json::json;

use super::engine::NativeEngine;
use super::syntax::Tree;
use crate::{Cancel, EngineError, Syntax, Version};

/// One for the text on disk, and one for the last commit.
const VERSIONS: usize = 2;
const THREADS: usize = 4;

type Known = (u64, Arc<Syntax>);

#[derive(Default)]
pub struct Trees {
    known: Mutex<HashMap<PathBuf, Vec<Known>>>,
}

impl Trees {
    fn find(&self, file: &Path, text: u64) -> Option<Arc<Syntax>> {
        let known = self.known.lock().unwrap_or_else(PoisonError::into_inner);
        let mut versions = known.get(file)?.iter();
        let (_, tree) = versions.find(|(known, _)| *known == text)?;
        Some(Arc::clone(tree))
    }

    fn keep(&self, file: &Path, text: u64, tree: &Arc<Syntax>) {
        let mut known = self.known.lock().unwrap_or_else(PoisonError::into_inner);
        let versions = known.entry(file.to_owned()).or_default();
        if versions.len() == VERSIONS {
            versions.remove(0);
        }
        versions.push((text, Arc::clone(tree)));
    }
}

type Found = Result<Vec<Option<Arc<Syntax>>>, EngineError>;

impl NativeEngine {
    pub(super) fn read_syntax(
        &self,
        version: &Version,
        files: &[PathBuf],
        cancel: &Cancel,
    ) -> Found {
        let read = |files: &[PathBuf]| -> Found {
            let trees = files.iter().map(|file| self.tree_of(version, file, cancel));
            trees.collect()
        };
        let share = files.len().div_ceil(THREADS).max(1);
        let parts: Vec<_> = thread::scope(|scope| {
            let parts = files.chunks(share);
            let parts: Vec<_> = parts
                .map(|files| scope.spawn(move || read(files)))
                .collect();
            let parts = parts.into_iter();
            parts
                .map(|part| part.join().unwrap_or(Err(EngineError::Stopped)))
                .collect()
        });
        let parts: Result<Vec<_>, _> = parts.into_iter().collect();
        Ok(parts?.into_iter().flatten().collect())
    }

    fn tree_of(
        &self,
        version: &Version,
        file: &Path,
        cancel: &Cancel,
    ) -> Result<Option<Arc<Syntax>>, EngineError> {
        let text = match version.texts.get(file) {
            Some(text) => text.clone(),
            None if version.missing.iter().any(|missing| missing == file) => return Ok(None),
            None => match fs::read(file) {
                Ok(text) => String::from_utf8_lossy(&text).into_owned(),
                Err(_) => return Ok(None),
            },
        };
        let mut hasher = DefaultHasher::new();
        text.hash(&mut hasher);
        let key = hasher.finish();
        if let Some(tree) = self.trees.find(file, key) {
            return Ok(Some(tree));
        }
        let params = json!({ "fileName": file, "sourceText": text, "options": {} });
        let answer = self.api.request("createSourceFile", &params, cancel)?;
        let tree = Tree::read(&answer).map(|tree| Arc::new(tree.with_text(&text)));
        if let Some(tree) = &tree {
            self.trees.keep(file, key, tree);
        }
        Ok(tree)
    }
}
