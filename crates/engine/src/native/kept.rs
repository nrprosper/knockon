//! Versions of the code that stay loaded, because questions about one come in groups.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use serde_json::{Value, json};

use super::engine::lock;
use super::rpc::Rpc;
use crate::{Cancel, EngineError, Version};

/// Enough for a few agents and the last commit. Each holds the types of what it was asked about.
const VERSIONS: usize = 4;

/// A project in one version, for as long as somebody uses it.
pub struct Snapshot {
    api: Arc<Rpc>,
    snapshot: Value,
    project: Value,
}

impl Snapshot {
    pub fn new(api: Arc<Rpc>, snapshot: Value, project: Value) -> Self {
        Self {
            api,
            snapshot,
            project,
        }
    }

    /// The names that every question repeats.
    pub fn names(&self) -> Value {
        json!({ "snapshot": self.snapshot, "project": self.project })
    }
}

impl Drop for Snapshot {
    fn drop(&mut self) {
        let name = json!({ "snapshot": self.snapshot });
        let _ = self.api.request("release", &name, &Cancel::default());
    }
}

/// The versions that were asked about last, the latest at the end.
#[derive(Default)]
pub struct Kept(Mutex<State>);

#[derive(Default)]
struct State {
    /// Grows with every change on disk, because versions are told by how they differ from it.
    age: u64,
    versions: Vec<Loaded>,
}

struct Loaded {
    version: Version,
    projects: HashMap<PathBuf, Arc<Snapshot>>,
}

impl Kept {
    pub fn find_or_make(
        &self,
        version: &Version,
        config: &Path,
        make: impl FnOnce() -> Result<Snapshot, EngineError>,
    ) -> Result<Arc<Snapshot>, EngineError> {
        let mut state = lock(&self.0);
        let age = state.age;
        let mut known = state.versions.iter();
        if let Some(index) = known.position(|known| known.version == *version) {
            let loaded = state.versions.remove(index);
            let found = loaded.projects.get(config).cloned();
            state.versions.push(loaded);
            if let Some(found) = found {
                return Ok(found);
            }
        }
        drop(state);

        let made = Arc::new(make()?);
        let mut gone = Vec::new();
        let mut state = lock(&self.0);
        if state.age == age {
            let (config, snapshot) = (config.to_owned(), Arc::clone(&made));
            let mut known = state.versions.iter_mut();
            match known.find(|known| known.version == *version) {
                Some(known) => drop(known.projects.insert(config, snapshot)),
                None => state.versions.push(Loaded {
                    version: version.clone(),
                    projects: HashMap::from([(config, snapshot)]),
                }),
            }
            let surplus = state.versions.len().saturating_sub(VERSIONS);
            gone.extend(state.versions.drain(..surplus));
        }
        // Letting go asks the engine, which nobody should wait for.
        drop(state);
        drop(gone);
        Ok(made)
    }

    pub fn forget(&self) {
        let mut state = lock(&self.0);
        state.age += 1;
        let gone = std::mem::take(&mut state.versions);
        drop(state);
        drop(gone);
    }
}
