//! Looks at code that isn't on disk, such as the version of the last commit.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use knockon_protocol::{Location, Problem};
use serde_json::{Value, json};

use super::answers::items;
use super::declarations::{self, language};
use super::engine::NativeEngine;
use super::syntax::{Offsets, Tree};
use crate::{Cancel, Declaration, EngineError, Position, Version};

/// `NoTruncation`, because two long types can differ at the end.
const WHOLE_TYPE: u32 = 1;

impl NativeEngine {
    pub(super) fn read_texts(
        &self,
        texts: &[(&Path, &str)],
        cancel: &Cancel,
    ) -> Result<Vec<Vec<Declaration>>, EngineError> {
        let documents: Vec<_> = texts.iter().map(|_| json!({ "uri": new_name() })).collect();
        // Opened together, because the server then prepares them all at once.
        for (document, (file, text)) in documents.iter().zip(texts) {
            let mut document = document.clone();
            document["languageId"] = json!(language(file));
            document["version"] = json!(1);
            document["text"] = json!(text);
            let opened = json!({ "textDocument": document });
            self.server.notify("textDocument/didOpen", &opened)?;
        }
        let found = documents.iter().zip(texts).map(|(document, (_, text))| {
            let params = json!({ "textDocument": document });
            let method = "textDocument/documentSymbol";
            let found = self.server.request(method, &params, cancel)?;
            Ok(declarations::read(&found, text))
        });
        let found: Result<Vec<_>, EngineError> = found.collect();
        for document in documents {
            let closed = json!({ "textDocument": document });
            self.server.notify("textDocument/didClose", &closed)?;
        }
        found
    }

    pub(super) fn check_version(
        &self,
        version: &Version,
        files: &[PathBuf],
        cancel: &Cancel,
    ) -> Result<Vec<Problem>, EngineError> {
        let exists = |file: &&PathBuf| !version.missing.contains(file);
        let files: Vec<_> = files.iter().filter(exists).cloned().collect();
        let mut problems = Vec::new();
        for (config, files) in self.by_config(&files) {
            problems.extend(self.in_version(version, &config, cancel, |project| {
                self.diagnostics(project.names.clone(), Some(&files), cancel)
            })?);
        }
        Ok(problems)
    }

    pub(super) fn find_usages(
        &self,
        version: &Version,
        places: &[Position],
        among: &[PathBuf],
        cancel: &Cancel,
    ) -> Result<Vec<Vec<Location>>, EngineError> {
        let mut found = vec![Vec::new(); places.len()];
        for config in self.by_config(among).into_keys() {
            self.in_version(version, &config, cancel, |project| {
                for (place, found) in places.iter().zip(&mut found) {
                    found.extend(project.usages(place)?);
                }
                Ok(())
            })?;
        }
        for found in &mut found {
            found.sort_unstable();
            found.dedup();
        }
        Ok(found)
    }

    pub(super) fn read_types(
        &self,
        version: &Version,
        places: &[Position],
        cancel: &Cancel,
    ) -> Result<Vec<Option<String>>, EngineError> {
        let mut found = vec![None; places.len()];
        let files: Vec<_> = places.iter().map(|place| place.file.clone()).collect();
        for (config, files) in self.by_config(&files) {
            self.in_version(version, &config, cancel, |project| {
                for (place, found) in places.iter().zip(&mut found) {
                    if files.contains(&place.file) {
                        *found = project.type_of(place)?;
                    }
                }
                Ok(())
            })?;
        }
        Ok(found)
    }

    /// Makes a copy of a project in which some files are different. Nothing else sees it.
    fn in_version<T>(
        &self,
        version: &Version,
        config: &Path,
        cancel: &Cancel,
        action: impl FnOnce(&mut Project<'_>) -> Result<T, EngineError>,
    ) -> Result<T, EngineError> {
        let (created, changed): (Vec<_>, Vec<_>) =
            version.texts.keys().partition(|file| !file.exists());
        let changes = json!({
            "fileSystem": {
                "kind": "layer",
                "files": version.texts,
                "removedPaths": version.missing,
            },
            "fileNotifications": {
                "changed": changed,
                "created": created,
                "deleted": version.missing,
            },
            "ensurePrograms": [config],
        });
        self.with_snapshot(config, |current| {
            let params = json!({ "snapshot": current["snapshot"], "changes": changes });
            let copy = self.api.request("updateSnapshot", &params, cancel)?;
            // The copy only names the projects that became different.
            let project = project_of(&copy, config).or_else(|| project_of(current, config));
            let result = match project {
                Some(project) => action(&mut Project {
                    engine: self,
                    names: json!({ "snapshot": copy["snapshot"], "project": project }),
                    version,
                    cancel,
                    files: HashMap::new(),
                }),
                None => Err(EngineError::Reported(format!(
                    "{} isn't loaded",
                    config.display()
                ))),
            };
            let name = json!({ "snapshot": copy["snapshot"] });
            self.api.request("release", &name, &Cancel::default())?;
            result
        })
    }
}

/// The number of a loaded project in a snapshot.
pub fn project_of<'a>(snapshot: &'a Value, config: &Path) -> Option<&'a Value> {
    let mut projects = items(&snapshot["projects"]);
    let found = projects.find(|project| project["configFileName"].as_str() == config.to_str());
    found.map(|project| &project["handle"])
}

/// One project in another version of the code.
struct Project<'a> {
    engine: &'a NativeEngine,
    /// The snapshot and the project, which every question repeats.
    names: Value,
    version: &'a Version,
    cancel: &'a Cancel,
    files: HashMap<PathBuf, Option<(Tree, Offsets)>>,
}

impl Project<'_> {
    fn ask(&self, method: &str, details: Value) -> Result<Value, EngineError> {
        let mut params = self.names.clone();
        if let (Value::Object(params), Value::Object(details)) = (&mut params, details) {
            params.extend(details);
        }
        self.engine.api.request(method, &params, self.cancel)
    }

    /// Returns nothing when the project doesn't include the file.
    fn file(&mut self, file: &Path) -> Result<Option<&(Tree, Offsets)>, EngineError> {
        if !self.files.contains_key(file) {
            let answer = self.ask("getSourceFile", json!({ "file": file }))?;
            let on_disk = || {
                let text = std::fs::read(file).unwrap_or_default();
                Offsets::new(&String::from_utf8_lossy(&text))
            };
            let text = self.version.texts.get(file);
            let offsets = text.map_or_else(on_disk, |text| Offsets::new(text));
            let read = Tree::read(&answer).map(|tree| (tree, offsets));
            self.files.insert(file.to_owned(), read);
        }
        Ok(self.files.get(file).and_then(Option::as_ref))
    }

    fn usages(&mut self, place: &Position) -> Result<Vec<Location>, EngineError> {
        let Some((tree, offsets)) = self.file(&place.file)? else {
            return Ok(Vec::new());
        };
        let offset = offsets.offset(place.line, place.column);
        let Some((offset, node)) = offset.and_then(|offset| Some((offset, tree.at(offset)?)))
        else {
            return Ok(Vec::new());
        };
        let at = json!({ "file": place.file, "position": offset });
        let symbol = self.ask("getSymbolAtPosition", at)?;
        // A name looks like `34.173.#12./src/users.ts`, and questions leave out the kind and path.
        let Some(file) = items(&symbol["declarations"])
            .filter_map(|name| name.as_str().and_then(read_name))
            .find_map(|(_, id, path)| (Path::new(path) == place.file).then(|| id.to_owned()))
        else {
            return Ok(Vec::new());
        };
        let details = json!({ "node": format!("{node}.{file}"), "position": offset });
        let answer = self.ask("getReferencedSymbolsForNode", details)?;
        let mut found = Vec::new();
        for name in items(&answer).flat_map(|symbol| items(&symbol["references"])) {
            let Some((node, _, path)) = name.as_str().and_then(read_name) else {
                continue;
            };
            let file = Path::new(path);
            let Some((tree, offsets)) = self.file(file)? else {
                continue;
            };
            let place = tree.span(node).and_then(|span| offsets.name(span));
            found.extend(place.map(|(line, column)| Location {
                file: file.to_owned(),
                line,
                column,
            }));
        }
        Ok(found)
    }

    fn type_of(&mut self, place: &Position) -> Result<Option<String>, EngineError> {
        let Some((_, offsets)) = self.file(&place.file)? else {
            return Ok(None);
        };
        let offset = offsets.offset(place.line, place.column);
        let at = json!({ "file": place.file, "position": offset });
        let found = self.ask("getTypeAtPosition", at)?;
        if found["id"].is_null() {
            return Ok(None);
        }
        let details = json!({ "type": found["id"], "flags": WHOLE_TYPE });
        let text = self.ask("typeToString", details)?;
        Ok(text.as_str().map(str::to_owned))
    }
}

/// Splits the name of a node into its number, its file and the path of that file.
fn read_name(name: &str) -> Option<(usize, &str, &str)> {
    let mut parts = name.splitn(4, '.');
    let (node, _, file, path) = (parts.next()?, parts.next()?, parts.next()?, parts.next()?);
    Some((node.parse().ok()?, file, path))
}

// Not a path, so such a text never shows up among the files of the project.
fn new_name() -> String {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let number = NEXT.fetch_add(1, Ordering::Relaxed);
    format!("untitled:knockon-{number}")
}
