use std::path::{Path, PathBuf};
use std::sync::Arc;

use knockon_protocol::{Confirmation, Location, OutlineSymbol, Problem, Symbol};

use super::Copied;
use crate::{
    Cancel, CodeEngine, Declaration, EngineError, FileChange, FoundSymbols, OnProblems, Origin,
    Position, Role, Syntax, TextEdit, Version,
};

impl CodeEngine for Copied<'_> {
    fn file_count(&self) -> u32 {
        self.engine.file_count()
    }

    // An edit changes types, and with them what other files use. So nothing is taken for granted.
    fn usages(&self, position: &Position, cancel: &Cancel) -> Result<Vec<Location>, EngineError> {
        let known = match self.in_project(position, cancel)? {
            Some(place) => self.engine.usages(&place, cancel)?,
            None => Vec::new(),
        };
        if self.is_the_same() {
            return Ok(known
                .into_iter()
                .map(|at| self.with_copy_path(at))
                .collect());
        }
        let place = self.with_project_path(position);
        // These tell in which projects of a monorepo to look.
        let mut among: Vec<_> = known.into_iter().map(|at| at.file).collect();
        among.extend(self.version.texts.keys().cloned());
        among.push(place.file.clone());
        among.sort_unstable();
        among.dedup();
        let found = self
            .engine
            .usages_in(&self.version, &[place], &among, cancel)?;
        let found = found.into_iter().flatten();
        Ok(found.map(|at| self.with_copy_path(at)).collect())
    }

    fn definition(
        &self,
        position: &Position,
        cancel: &Cancel,
    ) -> Result<Vec<Location>, EngineError> {
        match self.in_project(position, cancel)? {
            Some(place) => self.symbols_in_copy(self.engine.definition(&place, cancel)?, cancel),
            None => Ok(vec![itself(position)]),
        }
    }

    fn implementations(
        &self,
        position: &Position,
        cancel: &Cancel,
    ) -> Result<Vec<Location>, EngineError> {
        match self.in_project(position, cancel)? {
            Some(place) => {
                self.symbols_in_copy(self.engine.implementations(&place, cancel)?, cancel)
            }
            None => Ok(vec![itself(position)]),
        }
    }

    fn describe(
        &self,
        position: &Position,
        cancel: &Cancel,
    ) -> Result<Option<String>, EngineError> {
        let place = self.with_project_path(position);
        if !self.version.texts.contains_key(&place.file) {
            return self.engine.describe(&place, cancel);
        }
        let types = self.engine.types_in(&self.version, &[place], cancel)?;
        Ok(types.into_iter().next().flatten())
    }

    fn symbols(&self, text: &str, cancel: &Cancel) -> Result<FoundSymbols, EngineError> {
        let known = self.engine.symbols(text, cancel)?;
        let is_edited = |symbol: &Symbol| self.lines.contains_key(&symbol.location.file);
        let mut symbols: Vec<_> = known
            .symbols
            .into_iter()
            .filter(|symbol| !is_edited(symbol))
            .map(|mut symbol| {
                symbol.location = self.with_copy_path(symbol.location);
                symbol
            })
            .collect();
        let written = self.symbols_of_edited(text, cancel)?;
        // The best match comes first, wherever it was found.
        let (exact, others): (Vec<_>, Vec<_>) = written
            .into_iter()
            .partition(|symbol| symbol.name.eq_ignore_ascii_case(text));
        symbols.splice(0..0, exact);
        symbols.extend(others);
        Ok(FoundSymbols {
            symbols,
            is_partial: known.is_partial,
        })
    }

    fn declarations(&self, file: &Path, cancel: &Cancel) -> Result<Vec<Declaration>, EngineError> {
        self.declared_in_copy(&self.to_project(file), cancel)
    }

    fn declarations_in(
        &self,
        texts: &[(&Path, &str)],
        cancel: &Cancel,
    ) -> Result<Vec<Vec<Declaration>>, EngineError> {
        self.engine.declarations_in(texts, cancel)
    }

    fn problems(&self, file: &Path, cancel: &Cancel) -> Result<Vec<Problem>, EngineError> {
        if self.is_the_same() {
            let found = self.engine.problems(&self.to_project(file), cancel)?;
            return Ok(self.problems_with_copy_path(found));
        }
        self.problems_in(&Version::default(), &[file.to_owned()], cancel)
    }

    fn problems_in(
        &self,
        version: &Version,
        files: &[PathBuf],
        cancel: &Cancel,
    ) -> Result<Vec<Problem>, EngineError> {
        let (version, files) = (self.version(version), self.all_to_project(files));
        let found = self.engine.problems_in(&version, &files, cancel)?;
        Ok(self.problems_with_copy_path(found))
    }

    fn usages_in(
        &self,
        version: &Version,
        places: &[Position],
        among: &[PathBuf],
        cancel: &Cancel,
    ) -> Result<Vec<Vec<Location>>, EngineError> {
        let (version, among) = (self.version(version), self.all_to_project(among));
        let places = self.places_in_project(places);
        let found = self
            .engine
            .usages_in(&version, &places, &among, cancel)?
            .into_iter();
        let found = found.map(|usages| {
            let usages = usages.into_iter();
            usages.map(|at| self.with_copy_path(at)).collect()
        });
        Ok(found.collect())
    }

    fn types_in(
        &self,
        version: &Version,
        places: &[Position],
        cancel: &Cancel,
    ) -> Result<Vec<Option<String>>, EngineError> {
        let places = self.places_in_project(places);
        self.engine
            .types_in(&self.version(version), &places, cancel)
    }

    fn syntax(
        &self,
        version: &Version,
        files: &[PathBuf],
        cancel: &Cancel,
    ) -> Result<Vec<Option<Arc<Syntax>>>, EngineError> {
        let files = self.all_to_project(files);
        self.engine.syntax(&self.version(version), &files, cancel)
    }

    fn origins(
        &self,
        version: &Version,
        names: &[(PathBuf, Vec<u32>)],
        cancel: &Cancel,
    ) -> Result<Vec<Vec<Option<Origin>>>, EngineError> {
        let names: Vec<_> = names
            .iter()
            .map(|(file, offsets)| (self.to_project(file), offsets.clone()))
            .collect();
        let mut found = self
            .engine
            .origins(&self.version(version), &names, cancel)?;
        for origin in found.iter_mut().flatten().flatten() {
            origin.file = self.to_copy(&origin.file);
        }
        Ok(found)
    }

    fn sees(&self, from: &Path, file: &Path, cancel: &Cancel) -> Result<bool, EngineError> {
        let (from, file) = (self.to_project(from), self.to_project(file));
        self.engine.sees(&from, &file, cancel)
    }

    fn rename(
        &self,
        position: &Position,
        name: &str,
        cancel: &Cancel,
    ) -> Result<Vec<TextEdit>, EngineError> {
        self.only_without_edits()?;
        let place = self.with_project_path(position);
        let edits = self.engine.rename(&place, name, cancel)?;
        Ok(self.edits_in_copy(edits))
    }

    fn move_file(
        &self,
        from: &Path,
        to: &Path,
        cancel: &Cancel,
    ) -> Result<Vec<TextEdit>, EngineError> {
        self.only_without_edits()?;
        let (from, to) = (self.to_project(from), self.to_project(to));
        let edits = self.engine.move_file(&from, &to, cancel)?;
        Ok(self.edits_in_copy(edits))
    }

    fn all_problems(&self, _: &Cancel, _: &mut OnProblems<'_>) -> Result<(), EngineError> {
        Err(refused("a copy can't be checked as a whole, so name files"))
    }

    fn other_typescript(&self) -> Option<String> {
        None
    }

    fn confirm(&self, _: &[PathBuf], _: &Cancel) -> Result<Confirmation, EngineError> {
        Err(EngineError::NotAllowed)
    }

    fn files_changed(&self, _: &[FileChange]) -> Result<(), EngineError> {
        Ok(())
    }
}

impl Copied<'_> {
    fn with_copy_path(&self, at: Location) -> Location {
        Location {
            file: self.to_copy(&at.file),
            ..at
        }
    }

    fn problems_with_copy_path(&self, problems: Vec<Problem>) -> Vec<Problem> {
        let problems = problems.into_iter().map(|problem| Problem {
            start: self.with_copy_path(problem.start),
            ..problem
        });
        problems.collect()
    }

    fn places_in_project(&self, places: &[Position]) -> Vec<Position> {
        let places = places.iter();
        places.map(|place| self.with_project_path(place)).collect()
    }

    fn symbols_in_copy(
        &self,
        places: Vec<Location>,
        cancel: &Cancel,
    ) -> Result<Vec<Location>, EngineError> {
        let mut found = Vec::with_capacity(places.len());
        for place in places {
            found.extend(self.symbol_in_copy(&place, cancel)?);
        }
        Ok(found)
    }

    fn symbols_of_edited(&self, text: &str, cancel: &Cancel) -> Result<Vec<Symbol>, EngineError> {
        let wanted = text.to_lowercase();
        let texts: Vec<_> = self
            .version
            .texts
            .iter()
            .map(|(file, text)| (file.as_path(), text.as_str()))
            .collect();
        let declared = self.engine.declarations_in(&texts, cancel)?;
        let mut found = Vec::new();
        for ((file, _), declarations) in texts.iter().zip(declared) {
            let mut above: Vec<OutlineSymbol> = Vec::new();
            for declaration in declarations {
                let symbol = declaration.symbol;
                above.truncate(symbol.depth as usize);
                let is_wanted = symbol.name.to_lowercase().contains(&wanted);
                if is_wanted && declaration.role == Role::Symbol {
                    found.push(Symbol {
                        name: symbol.name.clone(),
                        kind: symbol.kind,
                        container: above.last().map(|holder| holder.name.clone()),
                        location: Location {
                            file: self.to_copy(file),
                            line: symbol.line,
                            column: symbol.column,
                        },
                    });
                }
                above.push(symbol);
            }
        }
        Ok(found)
    }

    fn edits_in_copy(&self, edits: Vec<TextEdit>) -> Vec<TextEdit> {
        let edits = edits.into_iter().map(|edit| TextEdit {
            start: self.with_copy_path(edit.start),
            ..edit
        });
        edits.collect()
    }

    fn only_without_edits(&self) -> Result<(), EngineError> {
        if self.is_the_same() {
            return Ok(());
        }
        Err(refused(
            "previews only work before the first edit in a copy, so make the change and check its impact",
        ))
    }
}

fn refused(reason: &str) -> EngineError {
    EngineError::Reported(reason.to_owned())
}

/// The answer for a symbol that only the copy has.
fn itself(position: &Position) -> Location {
    Location {
        file: position.file.clone(),
        line: position.line,
        column: position.column,
    }
}
