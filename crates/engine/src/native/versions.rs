//! Looks at code that isn't on disk, such as the version of the last commit.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use knockon_protocol::Problem;
use serde_json::{Value, json};

use super::declarations::{self, language};
use super::engine::NativeEngine;
use crate::{Cancel, Declaration, EngineError, Version};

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
            let found = self.with_snapshot(&config, |current| {
                let changed = self.lay_over(current, &config, version, cancel)?;
                let found = self.diagnostics(&changed, &config, Some(&files), cancel);
                let name = json!({ "snapshot": changed["snapshot"] });
                self.api.request("release", &name, &Cancel::default())?;
                found
            })?;
            problems.extend(found);
        }
        Ok(problems)
    }

    /// Makes a copy of a snapshot in which some files are different. Nothing else sees it.
    fn lay_over(
        &self,
        current: &Value,
        config: &Path,
        version: &Version,
        cancel: &Cancel,
    ) -> Result<Value, EngineError> {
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
        let params = json!({ "snapshot": current["snapshot"], "changes": changes });
        self.api.request("updateSnapshot", &params, cancel)
    }
}

// Not a path, so such a text never shows up among the files of the project.
fn new_name() -> String {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let number = NEXT.fetch_add(1, Ordering::Relaxed);
    format!("untitled:knockon-{number}")
}
