use std::collections::{HashMap, HashSet, VecDeque};
use std::env;
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Mutex, MutexGuard, PoisonError};

use knockon_protocol::Location;
use serde_json::{Value, json};

use super::config::{ConfigChain, Files, project_typescript};
use super::ownership;
use super::projects::find_configs;
use super::rpc::Rpc;
use super::uri;
use crate::{Cancel, ChangeKind, CodeEngine, EngineError, FileChange, OnProgress, Position};

pub struct NativeEngine {
    process: Mutex<Child>,
    server: Rpc,
    api: Rpc,
    root: PathBuf,
    adjusted: Mutex<HashMap<PathBuf, Adjusted>>,
    shortened: Mutex<HashMap<PathBuf, Vec<PathBuf>>>,
    files: u32,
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
            api,
            root: root.to_owned(),
            adjusted: Mutex::default(),
            shortened: Mutex::default(),
            files: 0,
        };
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
            let snapshot = self.api.request(
                "getCurrentLanguageServerSnapshot",
                &json!({ "changes": { "openProjects": [config], "ensurePrograms": true } }),
                &Cancel::default(),
            )?;
            files.extend(file_names(&snapshot));
            self.api.request(
                "release",
                &json!({ "snapshot": snapshot["snapshot"] }),
                &Cancel::default(),
            )?;
        }
        on_progress(total, total);
        // The server also lists the configs we opened, but those aren't code.
        files.retain(|file| !self.is_adjusted(Path::new(file)));
        Ok(count(files.len()))
    }

    // The API is a second connection, so it could overtake the configs we just sent.
    fn wait_for_server(&self) -> Result<(), EngineError> {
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
        let configs = projects
            .into_iter()
            .map(|(_, config)| config)
            .filter(|config| shortened.get(config).is_none_or(|files| !files.is_empty()))
            .collect();
        *lock(&self.shortened) = shortened;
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

    // A shortened list is fixed, so new and deleted files must be added to it.
    fn update_shortened(&self, changes: &[FileChange]) -> Result<(), EngineError> {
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

    fn is_adjusted(&self, file: &Path) -> bool {
        lock(&self.adjusted).contains_key(file)
    }
}

impl CodeEngine for NativeEngine {
    fn file_count(&self) -> u32 {
        self.files
    }

    fn usages(&self, position: &Position, cancel: &Cancel) -> Result<Vec<Location>, EngineError> {
        let found = self.server.request(
            "textDocument/references",
            &json!({
                "textDocument": { "uri": uri::from_path(&position.file) },
                "position": server_position(position)?,
                "context": { "includeDeclaration": true },
            }),
            cancel,
        )?;
        let mut locations: Vec<_> = found
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(location)
            .collect();
        locations.sort_unstable();
        locations.dedup();
        Ok(locations)
    }

    fn files_changed(&self, changes: &[FileChange]) -> Result<(), EngineError> {
        for change in changes
            .iter()
            .filter(|change| self.is_adjusted(&change.file))
        {
            self.adjust_config(&change.file)?;
        }
        let messages: Vec<_> = changes
            .iter()
            .map(|change| json!({ "uri": uri::from_path(&change.file), "type": change_type(change.kind) }))
            .collect();
        self.server.notify(
            "workspace/didChangeWatchedFiles",
            &json!({ "changes": messages }),
        )?;
        self.update_shortened(changes)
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
            "textDocument": { "references": {} },
            "workspace": { "didChangeWatchedFiles": { "dynamicRegistration": false } },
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

fn server_position(position: &Position) -> Result<Value, EngineError> {
    if !position.file.is_absolute() {
        return Err(EngineError::InvalidPosition(
            "the file path must be absolute".to_owned(),
        ));
    }
    match (position.line.checked_sub(1), position.column.checked_sub(1)) {
        (Some(line), Some(character)) => Ok(json!({ "line": line, "character": character })),
        _ => Err(EngineError::InvalidPosition(
            "lines and columns start at 1".to_owned(),
        )),
    }
}

fn location(found: &Value) -> Option<Location> {
    let start = &found["range"]["start"];
    Some(Location {
        file: uri::to_path(found["uri"].as_str()?)?,
        line: u32::try_from(start["line"].as_u64()?).ok()? + 1,
        column: u32::try_from(start["character"].as_u64()?).ok()? + 1,
    })
}

fn change_type(kind: ChangeKind) -> u8 {
    match kind {
        ChangeKind::Created => 1,
        ChangeKind::Changed => 2,
        ChangeKind::Deleted => 3,
    }
}

fn lock<T>(value: &Mutex<T>) -> MutexGuard<'_, T> {
    value.lock().unwrap_or_else(PoisonError::into_inner)
}

fn count(length: usize) -> u32 {
    u32::try_from(length).unwrap_or(u32::MAX)
}
