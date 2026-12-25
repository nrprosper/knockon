//! Reads syntax trees, and finds out what the names in them stand for.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;

use serde_json::{Value, json};

use super::answers::items;
use super::engine::NativeEngine;
use super::syntax::Tree;
use super::versions::{Project, read_name};
use crate::{Cancel, EngineError, Origin, Syntax, Version};

/// The flag of a symbol that only stands for another one, such as an import.
const ALIAS: u64 = 1 << 21;

impl NativeEngine {
    pub(super) fn read_syntax(
        &self,
        version: &Version,
        files: &[PathBuf],
        cancel: &Cancel,
    ) -> Result<Vec<Option<Syntax>>, EngineError> {
        let read = files.iter().map(|file| {
            let text = match version.texts.get(file) {
                Some(text) => text.clone(),
                None if version.missing.contains(file) => return Ok(None),
                None => match std::fs::read(file) {
                    Ok(text) => String::from_utf8_lossy(&text).into_owned(),
                    Err(_) => return Ok(None),
                },
            };
            let params = json!({ "fileName": file, "sourceText": text, "options": {} });
            let answer = self.api.request("createSourceFile", &params, cancel)?;
            Ok(Tree::read(&answer).map(|tree| tree.with_text(&text)))
        });
        read.collect()
    }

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
        let files: Vec<_> = names.iter().map(|(file, _)| file.clone()).collect();
        for (config, files) in self.by_config(&files) {
            let files: HashSet<_> = files.into_iter().collect();
            self.in_version(version, &config, cancel, |project| {
                let mut known = HashMap::new();
                for ((file, offsets), found) in names.iter().zip(&mut found) {
                    if files.contains(file) && !offsets.is_empty() {
                        let details = json!({ "file": file, "positions": offsets });
                        let symbols = project.ask("getSymbolsAtPositions", details)?;
                        for (symbol, found) in items(&symbols).zip(found) {
                            *found = origin(project, symbol, &mut known)?;
                        }
                    }
                }
                Ok(())
            })?;
        }
        Ok(found)
    }
}

/// Many files import the same thing, so each symbol is followed only once.
fn origin(
    project: &Project<'_>,
    symbol: &Value,
    known: &mut HashMap<String, Option<Origin>>,
) -> Result<Option<Origin>, EngineError> {
    if symbol["flags"]
        .as_u64()
        .is_none_or(|flags| flags & ALIAS == 0)
    {
        return Ok(declared(symbol));
    }
    let key = symbol["reference"].to_string();
    if let Some(origin) = known.get(&key) {
        return Ok(origin.clone());
    }
    let details = json!({ "symbol": symbol["reference"] });
    let origin = declared(&project.ask("getAliasedSymbol", details)?);
    known.insert(key, origin.clone());
    Ok(origin)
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
