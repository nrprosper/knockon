//! Looks at code that isn't on disk, such as the version of the last commit.

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};

use knockon_protocol::{Location, Problem};
use serde_json::{Value, json};

use super::answers::items;
use super::engine::NativeEngine;
use super::kept::Snapshot;
use super::problems::is_code;
use super::syntax::{Offsets, Tree};
use crate::{Cancel, EngineError, Position, Version};

/// `NoTruncation` and `UseFullyQualifiedType`, because two types can differ only at the end or in their file.
const WHOLE_TYPE: u32 = 1 | 64;

impl NativeEngine {
    pub(super) fn check_version(
        &self,
        version: &Version,
        files: &[PathBuf],
        cancel: &Cancel,
    ) -> Result<Vec<Problem>, EngineError> {
        let mut problems = Vec::new();
        let projects = self.by_config_in(version, files);
        for (config, files) in projects {
            problems.extend(self.in_version(version, &config, cancel, |project| {
                self.diagnostics(project.names.clone(), Some(&files), cancel)
            })?);
        }
        Ok(problems)
    }

    /// A new file isn't part of a project yet, so it goes to the one that it would join.
    fn by_config_in(
        &self,
        version: &Version,
        files: &[PathBuf],
    ) -> BTreeMap<PathBuf, Vec<PathBuf>> {
        let exists = |file: &&PathBuf| !version.missing.contains(file);
        let files = files.iter().filter(exists).cloned();
        let (known, new): (Vec<_>, Vec<_>) = files.partition(|file| file.exists());
        let mut projects = self.by_config(&known);
        for file in new.into_iter().filter(|file| is_code(file)) {
            if let Some(config) = self.config_around(&file) {
                projects.entry(config).or_default().push(file);
            }
        }
        projects
    }

    pub(super) fn find_usages(
        &self,
        version: &Version,
        places: &[Position],
        among: &[PathBuf],
        cancel: &Cancel,
    ) -> Result<Vec<Vec<Location>>, EngineError> {
        let mut found = vec![Vec::new(); places.len()];
        for config in self.by_config_in(version, among).into_keys() {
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
        for (config, files) in self.by_config_in(version, &files) {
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

    /// Asks about a project in which some files are different. Nothing else sees that.
    pub(super) fn in_version<T>(
        &self,
        version: &Version,
        config: &Path,
        cancel: &Cancel,
        action: impl FnOnce(&mut Project<'_>) -> Result<T, EngineError>,
    ) -> Result<T, EngineError> {
        if version.texts.is_empty() && version.missing.is_empty() {
            return self.with_snapshot(config, |current| {
                let project = project_of(current, config);
                let names = json!({ "snapshot": current["snapshot"], "project": project });
                action(&mut Project::new(self, names, version, cancel))
            });
        }
        let make = || self.load_version(version, config, cancel);
        let snapshot = self.kept.find_or_make(version, config, make)?;
        action(&mut Project::new(self, snapshot.names(), version, cancel))
    }

    fn load_version(
        &self,
        version: &Version,
        config: &Path,
        cancel: &Cancel,
    ) -> Result<Snapshot, EngineError> {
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
            let project = project.cloned().unwrap_or_default();
            let is_loaded = !project.is_null();
            let snapshot = Snapshot::new(self.api.clone(), copy["snapshot"].clone(), project);
            if is_loaded {
                return Ok(snapshot);
            }
            let reason = format!("{} isn't loaded", config.display());
            Err(EngineError::Reported(reason))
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
pub(super) struct Project<'a> {
    engine: &'a NativeEngine,
    /// The snapshot and the project, which every question repeats.
    names: Value,
    version: &'a Version,
    cancel: &'a Cancel,
    files: HashMap<PathBuf, Option<(Tree, Offsets)>>,
}

impl<'a> Project<'a> {
    fn new(
        engine: &'a NativeEngine,
        names: Value,
        version: &'a Version,
        cancel: &'a Cancel,
    ) -> Self {
        Self {
            engine,
            names,
            version,
            cancel,
            files: HashMap::new(),
        }
    }

    fn ask(&self, method: &str, details: Value) -> Result<Value, EngineError> {
        let params = self.params(details);
        self.engine.api.request(method, &params, self.cancel)
    }

    /// Asks many questions at once. A question that fails gives nothing.
    pub(super) fn ask_all(
        &self,
        method: &str,
        details: Vec<Value>,
    ) -> Result<Vec<Value>, EngineError> {
        const TOGETHER: usize = 200;
        let mut answers = Vec::with_capacity(details.len());
        let mut details = details.into_iter().peekable();
        while details.peek().is_some() {
            let questions = details.by_ref().take(TOGETHER);
            let requests: Vec<_> = questions
                .map(|details| json!({ "method": method, "params": self.params(details) }))
                .collect();
            let asked = requests.len();
            let params = json!({ "requests": requests });
            let mut found = self
                .engine
                .api
                .request("batchRequests", &params, self.cancel)?;
            for number in 0..asked {
                answers.push(found["responses"][number]["result"].take());
            }
        }
        Ok(answers)
    }

    fn params(&self, details: Value) -> Value {
        let mut params = self.names.clone();
        if let (Value::Object(params), Value::Object(details)) = (&mut params, details) {
            params.extend(details);
        }
        params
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
            // The word `constructor` has no node of its own.
            if node == 0 {
                found.extend((file == place.file).then(|| Location {
                    file: file.to_owned(),
                    line: place.line,
                    column: place.column,
                }));
                continue;
            }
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
pub(super) fn read_name(name: &str) -> Option<(usize, &str, &str)> {
    let mut parts = name.splitn(4, '.');
    let (node, _, file, path) = (parts.next()?, parts.next()?, parts.next()?, parts.next()?);
    Some((node.parse().ok()?, file, path))
}
