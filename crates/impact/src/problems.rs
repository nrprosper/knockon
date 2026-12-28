use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use knockon_engine::{Cancel, CodeEngine, EngineError, Version};
use knockon_git::{Edits, Replaced};
use knockon_protocol::{Location, Problem};

use crate::lines::forward;

/// Checks files now and before the edits, and keeps what is new.
pub struct Checker<'a> {
    engine: &'a dyn CodeEngine,
    cancel: &'a Cancel,
    before: &'a Version,
    /// Set when the code to check isn't what is on disk.
    now: Option<&'a Version>,
    moves: HashMap<PathBuf, Move>,
    pub renamed: Option<(String, String)>,
}

/// How an edited file came from its old version.
struct Move {
    old_path: Option<PathBuf>,
    replaced: Vec<Replaced>,
}

impl<'a> Checker<'a> {
    pub fn new(
        engine: &'a dyn CodeEngine,
        cancel: &'a Cancel,
        root: &Path,
        edits: &Edits,
        before: &'a Version,
        now: Option<&'a Version>,
    ) -> Self {
        let moves = edits.files.iter().map(|edit| {
            let old_path = edit.old_path.as_ref().map(|path| root.join(path));
            let replaced = edit.replaced.clone();
            (root.join(&edit.path), Move { old_path, replaced })
        });
        Self {
            engine,
            cancel,
            before,
            now,
            moves: moves.collect(),
            renamed: None,
        }
    }

    /// Returns the errors that these files didn't have before the edits.
    pub fn new_problems(&self, files: &[PathBuf]) -> Result<Vec<Problem>, EngineError> {
        let mut now = match self.now {
            Some(version) => self.engine.problems_in(version, files, self.cancel)?,
            None => {
                let mut found = Vec::new();
                for file in files {
                    found.extend(self.engine.problems(file, self.cancel)?);
                }
                found
            }
        };
        now.sort_unstable();
        now.dedup();
        // Most files have no errors, and then the old version doesn't matter.
        let broken: HashSet<_> = now.iter().map(|problem| &problem.start.file).collect();
        let old_paths: HashMap<_, _> = broken
            .into_iter()
            .filter_map(|file| match self.moves.get(file) {
                Some(moved) => Some((moved.old_path.clone()?, file.clone())),
                None => Some((file.clone(), file.clone())),
            })
            .collect();
        if old_paths.is_empty() {
            return Ok(now);
        }
        let files: Vec<_> = old_paths.keys().cloned().collect();
        let before = self.engine.problems_in(self.before, &files, self.cancel)?;
        let before = before.into_iter().filter_map(|mut problem| {
            problem
                .start
                .file
                .clone_from(old_paths.get(&problem.start.file)?);
            if let Some((old, new)) = &self.renamed {
                problem.message = with_name(&problem.message, old, new);
            }
            Some(problem)
        });
        Ok(self.subtract(now, before.collect()))
    }

    // Lines that weren't edited come first, so that they can't use up the errors of the others.
    fn subtract(&self, now: Vec<Problem>, mut before: Vec<Problem>) -> Vec<Problem> {
        let is_same =
            |old: &Problem, new: &Problem| old.start.file == new.start.file && old.code == new.code;
        // The code is the same, even if its types have other names now.
        let in_place = |old: &Problem, new: &Problem| {
            self.forward(&old.start.file, old.start.line) == Some(new.start.line)
                && old.start.column == new.start.column
        };
        let on_edited_line = |old: &Problem, new: &Problem| {
            let line = self.forward(&old.start.file, old.start.line);
            line.is_none() && old.message == new.message
        };
        let mut left = now;
        for fits in [
            &in_place as &dyn Fn(&Problem, &Problem) -> bool,
            &on_edited_line,
        ] {
            left.retain(|new| {
                let mut old = before.iter();
                let found = old.position(|old| is_same(old, new) && fits(old, new));
                found.map(|index| before.swap_remove(index)).is_none()
            });
        }
        left
    }

    /// Follows a place of the old version, unless its line was edited.
    pub fn follow(&self, mut old: Location) -> Option<Location> {
        let mut moves = self.moves.iter();
        let found = moves.find(|(_, moved)| moved.old_path.as_ref() == Some(&old.file));
        if let Some((file, moved)) = found {
            old.line = forward(&moved.replaced, old.line)?;
            old.file.clone_from(file);
        }
        old.file.is_file().then_some(old)
    }

    fn forward(&self, file: &Path, line: u32) -> Option<u32> {
        match self.moves.get(file) {
            Some(moved) => forward(&moved.replaced, line),
            None => Some(line),
        }
    }
}

/// Puts a new name into a text, wherever the old one stands as a whole word.
fn with_name(text: &str, old: &str, new: &str) -> String {
    let is_letter = |letter: char| letter.is_alphanumeric() || letter == '_' || letter == '$';
    let mut result = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(start) = rest.find(is_letter) {
        let word = &rest[start..];
        let end = word.find(|letter| !is_letter(letter)).unwrap_or(word.len());
        result.push_str(&rest[..start]);
        result.push_str(if word[..end] == *old {
            new
        } else {
            &word[..end]
        });
        rest = &word[end..];
    }
    result + rest
}
