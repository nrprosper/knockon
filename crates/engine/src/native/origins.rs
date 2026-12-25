//! Finds out what the names in the code stand for.

use std::collections::HashSet;
use std::path::PathBuf;
use std::thread;

use serde_json::{Value, json};

use super::answers::items;
use super::engine::NativeEngine;
use super::versions::{Project, read_name};
use crate::{Cancel, EngineError, Origin, Version};

/// The flag of a symbol that only stands for another one, such as an import.
const ALIAS: u64 = 1 << 21;

impl NativeEngine {
    pub(super) fn find_origins(
        &self,
        version: &Version,
        names: &[(PathBuf, Vec<u32>)],
        cancel: &Cancel,
    ) -> Result<Vec<Vec<Option<Origin>>>, EngineError> {
        let mut found: Vec<Vec<_>> = names
            .iter()
            .map(|(_, offsets)| vec![None; offsets.len()])
            .collect();
        let files = names.iter().filter(|(_, offsets)| !offsets.is_empty());
        let files: Vec<_> = files.map(|(file, _)| file.clone()).collect();
        let mut asked: Vec<Asked<'_>> = names.iter().zip(&mut found).collect();
        thread::scope(|scope| {
            let mut threads = Vec::new();
            for (config, files) in self.by_config(&files) {
                let files: HashSet<_> = files.into_iter().collect();
                let is_inside = |asked: &mut Asked<'_>| files.contains(&asked.0.0);
                let inside: Vec<_> = asked.extract_if(.., is_inside).collect();
                threads.push(scope.spawn(move || {
                    self.in_version(version, &config, cancel, |project| fill(project, inside))
                }));
            }
            let mut threads = threads.into_iter();
            threads.try_for_each(|thread| thread.join().unwrap_or(Err(EngineError::Stopped)))
        })?;
        Ok(found)
    }
}

/// The names of one file, and the room for their origins.
type Asked<'a> = (&'a (PathBuf, Vec<u32>), &'a mut Vec<Option<Origin>>);

/// Follows the imports among the names, and writes down where each one is declared.
fn fill(project: &Project<'_>, asked: Vec<Asked<'_>>) -> Result<(), EngineError> {
    let questions = asked
        .iter()
        .map(|((file, offsets), _)| json!({ "file": file, "positions": offsets }));
    let answers = project.ask_all("getSymbolsAtPositions", questions.collect())?;
    let (mut imports, mut waiting) = (Vec::new(), Vec::new());
    // A file can fail without an answer, so each file keeps to its own.
    for ((_, places), symbols) in asked.into_iter().zip(&answers) {
        for (place, symbol) in places.iter_mut().zip(items(symbols)) {
            let flags = symbol["flags"].as_u64().unwrap_or_default();
            if flags & ALIAS == 0 {
                *place = declared(symbol);
            } else {
                imports.push(json!({ "symbol": symbol["reference"] }));
                waiting.push(place);
            }
        }
    }
    let answers = project.ask_all("getAliasedSymbol", imports)?;
    for (place, symbol) in waiting.into_iter().zip(&answers) {
        *place = declared(symbol);
    }
    Ok(())
}

fn declared(symbol: &Value) -> Option<Origin> {
    // A class and an interface can share a name, and the class is what runs.
    let value = symbol["valueDeclaration"].as_str();
    let first = || items(&symbol["declarations"]).next()?.as_str();
    let (node, _, file) = read_name(value.or_else(first)?)?;
    Some(Origin {
        file: PathBuf::from(file),
        node,
        name: symbol["name"].as_str()?.to_owned(),
    })
}
