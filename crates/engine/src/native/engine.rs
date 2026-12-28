use std::collections::{HashMap, HashSet, VecDeque};
use std::env;
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use serde_json::{Value, json};

use super::config::{ConfigChain, Files, project_typescript};
use super::kept::Kept;
use super::ownership;
use super::projects::find_configs;
use super::rpc::Rpc;
use super::scratch::Scratch;
use super::trees::Trees;
use super::uri;
use crate::{Cancel, ChangeKind, EngineError, FileChange, OnProgress};

pub struct NativeEngine {
    process: Mutex<Child>,
    pub(super) server: Rpc,
    pub(super) api: Arc<Rpc>,
    root: PathBuf,
    configs: Mutex<Vec<PathBuf>>,
    adjusted: Mutex<HashMap<PathBuf, Adjusted>>,
    shortened: Mutex<HashMap<PathBuf, Vec<PathBuf>>>,
    members: Mutex<HashMap<PathBuf, Arc<HashSet<PathBuf>>>>,
    pub(super) files: u32,
    pub(super) scratch: Scratch,
    pub(super) trees: Trees,
    pub(super) kept: Kept,
}

#[derive(Default)]
struct Adjusted {
    version: u64,
    text: String,
}

impl NativeEngine {
    /// Starts the server and loads every project under `root`.
    pub fn start(
        executable: &Path,
        root: &Path,
        on_progress: &OnProgress,
    ) -> Result<Self, EngineError> {
        // Without a PATH the server can't run npm, so it can never download type packages.
        let mut process = Command::new(executable)
            .args(["--lsp", "--stdio"])
            .current_dir(root)
            .env_clear()
            .env("PATH", "/nonexistent")
            .envs(env::var_os("HOME").map(|home| ("HOME", home)))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit())
            .spawn()?;
        let (Some(output), Some(input)) = (process.stdout.take(), process.stdin.take()) else {
            return Err(EngineError::Stopped);
        };
        let server = Rpc::new(output, input);
        initialize(&server, root)?;
        let api = open_api(&server)?;
        let mut engine = Self {
            process: Mutex::new(process),
            server,
            api: Arc::new(api),
            root: root.to_owned(),
            configs: Mutex::default(),
            adjusted: Mutex::default(),
            shortened: Mutex::default(),
            members: Mutex::default(),
            files: 0,
            scratch: Scratch::default(),
            trees: Trees::default(),
            kept: Kept::default(),
        };
        engine.scratch.prepare(&engine.server)?;
        engine.files = engine.load_projects(on_progress)?;
        Ok(engine)
    }

    fn load_projects(&self, on_progress: &OnProgress) -> Result<u32, EngineError> {
        let configs = self.assign_files();
        self.adjust_shortened()?;
        for config in &configs {
            self.adjust_config(config)?;
        }
        self.wait_for_server()?;
        let total = count(configs.len());
        let mut files = HashSet::new();
        for (done, config) in configs.iter().enumerate() {
            on_progress(count(done), total);
            self.with_snapshot(config, |snapshot| {
                files.extend(file_names(snapshot));
                Ok(())
            })?;
        }
        on_progress(total, total);
        // The server also lists what we opened: configs, and a scratch document without a real path.
        files.retain(|file| {
            let file = Path::new(file);
            file.is_absolute() && !self.is_adjusted(file)
        });
        Ok(count(files.len()))
    }

    /// Opens one project for the time that `action` runs.
    pub(super) fn with_snapshot<T>(
        &self,
        config: &Path,
        action: impl FnOnce(&Value) -> Result<T, EngineError>,
    ) -> Result<T, EngineError> {
        let snapshot = self.api.request(
            "getCurrentLanguageServerSnapshot",
            &json!({ "changes": { "openProjects": [config], "ensurePrograms": true } }),
            &Cancel::default(),
        )?;
        let result = action(&snapshot);
        self.api.request(
            "release",
            &json!({ "snapshot": snapshot["snapshot"] }),
            &Cancel::default(),
        )?;
        result
    }

    pub(super) fn configs(&self) -> Vec<PathBuf> {
        lock(&self.configs).clone()
    }

    // The API is a second connection, so it could overtake what we just sent.
    pub(super) fn wait_for_server(&self) -> Result<(), EngineError> {
        match self
            .server
            .request("knockon/sync", &json!({}), &Cancel::default())
        {
            Ok(_) | Err(EngineError::Reported(_)) => Ok(()),
            Err(error) => Err(error),
        }
    }

    /// Decides which files each project loads, and returns the projects that have any.
    fn assign_files(&self) -> Vec<PathBuf> {
        let projects = self.projects();
        let shortened = ownership::shorten(&projects, &|config| self.files_of(config));
        let configs: Vec<_> = projects
            .into_iter()
            .map(|(_, config)| config)
            .filter(|config| shortened.get(config).is_none_or(|files| !files.is_empty()))
            .collect();
        *lock(&self.shortened) = shortened;
        lock(&self.configs).clone_from(&configs);
        configs
    }

    fn projects(&self) -> Vec<(ConfigChain, PathBuf)> {
        let mut pending = VecDeque::from(find_configs(&self.root));
        let mut seen: HashSet<_> = pending.iter().cloned().collect();
        let mut chains = Vec::new();
        while let Some(config) = pending.pop_front() {
            let Some(chain) = ConfigChain::read(&config, &|file| self.read_json(file)) else {
                continue;
            };
            let referenced = chain.references().into_iter();
            pending.extend(referenced.filter(|config| seen.insert(config.clone())));
            chains.push((chain, config));
        }
        chains
    }

    // The project's own file stays as it is. Only the server's in-memory copy changes.
    fn adjust_config(&self, config: &Path) -> Result<(), EngineError> {
        let read = |file: &Path| self.read_json(file);
        let version = config
            .parent()
            .and_then(|directory| project_typescript(directory, &read));
        let Some(chain) = ConfigChain::read(config, &read) else {
            return Ok(());
        };
        let shortened = lock(&self.shortened);
        let files = match shortened.get(config) {
            Some(files) => Files::Only(files),
            None if !chain.names_files()
                && chain.parents().any(|parent| shortened.contains_key(parent)) =>
            {
                Files::NotInherited
            }
            None => Files::Unchanged,
        };
        let Some(text) = chain.adjusted(version, &files) else {
            return Ok(());
        };
        drop(shortened);
        let mut all = lock(&self.adjusted);
        let adjusted = all.entry(config.to_owned()).or_default();
        let (uri, text) = (uri::from_path(config), text.to_string());
        if adjusted.text == text {
            return Ok(());
        }
        adjusted.version += 1;
        adjusted.text.clone_from(&text);
        let version = adjusted.version;
        if version == 1 {
            let document = json!({ "uri": uri, "languageId": "json", "version": 1, "text": text });
            return self
                .server
                .notify("textDocument/didOpen", &json!({ "textDocument": document }));
        }
        let document = json!({ "uri": uri, "version": version });
        self.server.notify(
            "textDocument/didChange",
            &json!({ "textDocument": document, "contentChanges": [{ "text": text }] }),
        )
    }

    fn read_json(&self, file: &Path) -> Option<Value> {
        let mut reply = self
            .api
            .request(
                "readConfigFile",
                &json!({ "file": file }),
                &Cancel::default(),
            )
            .ok()?;
        Some(reply["config"].take()).filter(Value::is_object)
    }

    /// The files of a project, remembered until files come or go.
    pub(super) fn members_of(&self, config: &Path) -> Arc<HashSet<PathBuf>> {
        // Kept locked while it asks, so an old answer can't outlive `forget_members`.
        let mut members = lock(&self.members);
        let files = members.entry(config.to_owned()).or_insert_with(|| {
            let files = self.files_of(config).unwrap_or_default();
            Arc::new(files.into_iter().collect())
        });
        Arc::clone(files)
    }

    pub(super) fn forget_members(&self, changes: &[FileChange]) {
        let is_config = |file: &Path| {
            file.extension()
                .is_some_and(|extension| extension == "json")
        };
        let matters =
            |change: &FileChange| change.kind != ChangeKind::Changed || is_config(&change.file);
        if changes.iter().any(matters) {
            lock(&self.members).clear();
        }
    }

    fn files_of(&self, config: &Path) -> Option<Vec<PathBuf>> {
        let parsed = self
            .api
            .request(
                "parseConfigFile",
                &json!({ "file": config }),
                &Cancel::default(),
            )
            .ok()?;
        let files = parsed["fileNames"].as_array()?;
        Some(
            files
                .iter()
                .filter_map(Value::as_str)
                .map(PathBuf::from)
                .collect(),
        )
    }

    pub(super) fn adjust_changed(&self, changes: &[FileChange]) -> Result<(), EngineError> {
        let mut configs = changes
            .iter()
            .filter(|change| self.is_adjusted(&change.file));
        configs.try_for_each(|change| self.adjust_config(&change.file))
    }

    // A shortened list is fixed, so new and deleted files must be added to it.
    pub(super) fn update_shortened(&self, changes: &[FileChange]) -> Result<(), EngineError> {
        let is_affected = changes
            .iter()
            .any(|change| change.kind != ChangeKind::Changed || self.is_adjusted(&change.file));
        if !is_affected || lock(&self.shortened).is_empty() {
            return Ok(());
        }
        self.assign_files();
        self.adjust_shortened()
    }

    fn adjust_shortened(&self) -> Result<(), EngineError> {
        let configs: Vec<_> = lock(&self.shortened).keys().cloned().collect();
        configs
            .iter()
            .try_for_each(|config| self.adjust_config(config))
    }

    pub(super) fn is_adjusted(&self, file: &Path) -> bool {
        lock(&self.adjusted).contains_key(file)
    }
}

impl Drop for NativeEngine {
    fn drop(&mut self) {
        let mut process = lock(&self.process);
        let _ = process.kill();
        let _ = process.wait();
    }
}

fn initialize(server: &Rpc, root: &Path) -> Result<(), EngineError> {
    let root = uri::from_path(root);
    let params = json!({
        "processId": std::process::id(),
        "rootUri": root,
        "workspaceFolders": [{ "uri": root, "name": "project" }],
        "capabilities": {
            "textDocument": {
                "references": {},
                "definition": {},
                "implementation": {},
                "hover": { "contentFormat": ["markdown"] },
                "documentSymbol": { "hierarchicalDocumentSymbolSupport": true },
                "diagnostic": {},
                "rename": {},
            },
            "workspace": {
                "didChangeWatchedFiles": { "dynamicRegistration": false },
                "fileOperations": { "willRename": true },
            },
        },
        "initializationOptions": {
            "userPreferences": { "disableAutomaticTypeAcquisition": true },
        },
    });
    server.request("initialize", &params, &Cancel::default())?;
    server.notify("initialized", &json!({}))
}

fn open_api(server: &Rpc) -> Result<Rpc, EngineError> {
    let session = server.request(
        "custom/initializeAPISession",
        &json!({}),
        &Cancel::default(),
    )?;
    let socket = session["pipe"].as_str().ok_or(EngineError::Stopped)?;
    let stream = UnixStream::connect(socket)?;
    let api = Rpc::new(stream.try_clone()?, stream);
    api.request("initialize", &json!({}), &Cancel::default())?;
    Ok(api)
}

fn file_names(snapshot: &Value) -> impl Iterator<Item = String> + '_ {
    snapshot["projects"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|project| project["parsedCommandLine"]["fileNames"].as_array())
        .flatten()
        .filter_map(Value::as_str)
        .map(str::to_owned)
}

pub(super) fn lock<T>(value: &Mutex<T>) -> MutexGuard<'_, T> {
    value.lock().unwrap_or_else(PoisonError::into_inner)
}

pub(super) fn count(length: usize) -> u32 {
    u32::try_from(length).unwrap_or(u32::MAX)
}
