use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use knockon_protocol::{Confirmation, Location, Problem};
use serde_json::{Value, json};

use super::engine::{NativeEngine, count};
use super::versions::project_of;
use super::{answers, declarations, description, edits, problems, symbols, uri};
use crate::{
    Cancel, ChangeKind, CodeEngine, Declaration, EngineError, FileChange, FoundSymbols, OnProblems,
    Origin, Position, Syntax, TextEdit, Version,
};

impl CodeEngine for NativeEngine {
    fn file_count(&self) -> u32 {
        self.files
    }

    fn usages(&self, position: &Position, cancel: &Cancel) -> Result<Vec<Location>, EngineError> {
        let mut params = place(position)?;
        params["context"] = json!({ "includeDeclaration": true });
        let found = self
            .server
            .request("textDocument/references", &params, cancel)?;
        Ok(answers::locations(&found))
    }

    fn definition(
        &self,
        position: &Position,
        cancel: &Cancel,
    ) -> Result<Vec<Location>, EngineError> {
        let found = self
            .server
            .request("textDocument/definition", &place(position)?, cancel)?;
        Ok(answers::locations(&found))
    }

    fn implementations(
        &self,
        position: &Position,
        cancel: &Cancel,
    ) -> Result<Vec<Location>, EngineError> {
        let found =
            self.server
                .request("textDocument/implementation", &place(position)?, cancel)?;
        Ok(answers::locations(&found))
    }

    fn describe(
        &self,
        position: &Position,
        cancel: &Cancel,
    ) -> Result<Option<String>, EngineError> {
        let found = self
            .server
            .request("textDocument/hover", &place(position)?, cancel)?;
        Ok(found["contents"]["value"]
            .as_str()
            .and_then(description::plain))
    }

    fn symbols(&self, text: &str, cancel: &Cancel) -> Result<FoundSymbols, EngineError> {
        let found = self
            .server
            .request("workspace/symbol", &json!({ "query": text }), cancel)?;
        Ok(FoundSymbols {
            is_partial: answers::items(&found).count() >= symbols::SERVER_LIMIT,
            symbols: symbols::ranked(&found, text),
        })
    }

    fn declarations(&self, file: &Path, cancel: &Cancel) -> Result<Vec<Declaration>, EngineError> {
        let found = self
            .server
            .request("textDocument/documentSymbol", &document(file)?, cancel)?;
        let text = std::fs::read(file).unwrap_or_default();
        Ok(declarations::read(&found, &String::from_utf8_lossy(&text)))
    }

    fn declarations_in(
        &self,
        texts: &[(&Path, &str)],
        cancel: &Cancel,
    ) -> Result<Vec<Vec<Declaration>>, EngineError> {
        self.scratch.read(&self.server, texts, cancel)
    }

    fn problems_in(
        &self,
        version: &Version,
        files: &[PathBuf],
        cancel: &Cancel,
    ) -> Result<Vec<Problem>, EngineError> {
        self.check_version(version, files, cancel)
    }

    fn usages_in(
        &self,
        version: &Version,
        places: &[Position],
        among: &[PathBuf],
        cancel: &Cancel,
    ) -> Result<Vec<Vec<Location>>, EngineError> {
        self.find_usages(version, places, among, cancel)
    }

    fn syntax(
        &self,
        version: &Version,
        files: &[PathBuf],
        cancel: &Cancel,
    ) -> Result<Vec<Option<Arc<Syntax>>>, EngineError> {
        self.read_syntax(version, files, cancel)
    }

    fn origins(
        &self,
        version: &Version,
        names: &[(PathBuf, Vec<u32>)],
        cancel: &Cancel,
    ) -> Result<Vec<Vec<Option<Origin>>>, EngineError> {
        self.find_origins(version, names, cancel)
    }

    fn sees(&self, from: &Path, file: &Path, cancel: &Cancel) -> Result<bool, EngineError> {
        let projects = self.by_config(&[from.to_owned()]);
        let Some(config) = projects.keys().next() else {
            return Ok(false);
        };
        self.with_snapshot(config, |snapshot| {
            let project = project_of(snapshot, config);
            let mut params = json!({ "snapshot": snapshot["snapshot"], "project": project });
            params["file"] = json!(file);
            let found = self.api.request("getSourceFile", &params, cancel)?;
            Ok(!found.is_null())
        })
    }

    fn rename(
        &self,
        position: &Position,
        name: &str,
        cancel: &Cancel,
    ) -> Result<Vec<TextEdit>, EngineError> {
        let mut params = place(position)?;
        params["newName"] = json!(name);
        let found = self
            .server
            .request("textDocument/rename", &params, cancel)?;
        Ok(edits::read(&found))
    }

    fn move_file(
        &self,
        from: &Path,
        to: &Path,
        cancel: &Cancel,
    ) -> Result<Vec<TextEdit>, EngineError> {
        let file = json!({ "oldUri": uri::from_path(from), "newUri": uri::from_path(to) });
        let params = json!({ "files": [file] });
        let found = self
            .server
            .request("workspace/willRenameFiles", &params, cancel)?;
        let mut edits = edits::read(&found);
        // The engine read another text than the one on disk, so its places don't fit.
        edits.retain(|edit| !self.is_adjusted(&edit.start.file));
        Ok(edits)
    }

    fn types_in(
        &self,
        version: &Version,
        places: &[Position],
        cancel: &Cancel,
    ) -> Result<Vec<Option<String>>, EngineError> {
        self.read_types(version, places, cancel)
    }

    fn problems(&self, file: &Path, cancel: &Cancel) -> Result<Vec<Problem>, EngineError> {
        if !problems::is_code(file) || !file.is_file() {
            return Ok(Vec::new());
        }
        let found = self
            .server
            .request("textDocument/diagnostic", &document(file)?, cancel)?;
        Ok(problems::in_file(file, &found))
    }

    fn all_problems(
        &self,
        cancel: &Cancel,
        on_problems: &mut OnProblems<'_>,
    ) -> Result<(), EngineError> {
        let configs = self.configs();
        let total = count(configs.len());
        on_problems(Vec::new(), 0, total);
        let mut seen = HashSet::new();
        for (done, config) in configs.iter().enumerate() {
            let mut found = self.problems_of(config, cancel)?;
            // A file that belongs to two projects is checked twice.
            found.retain(|problem| seen.insert((problem.start.clone(), problem.code)));
            on_problems(found, count(done) + 1, total);
        }
        Ok(())
    }

    fn other_typescript(&self) -> Option<String> {
        self.other_compiler().map(|compiler| compiler.version)
    }

    fn confirm(&self, files: &[PathBuf], cancel: &Cancel) -> Result<Confirmation, EngineError> {
        self.confirm_files(files, cancel)
    }

    fn files_changed(&self, changes: &[FileChange]) -> Result<(), EngineError> {
        self.adjust_changed(changes)?;
        let messages: Vec<_> = changes
            .iter()
            .map(|change| json!({ "uri": uri::from_path(&change.file), "type": change_type(change.kind) }))
            .collect();
        self.server.notify(
            "workspace/didChangeWatchedFiles",
            &json!({ "changes": messages }),
        )?;
        self.update_shortened(changes)?;
        self.wait_for_server()?;
        self.forget_members(changes);
        self.kept.forget();
        Ok(())
    }
}

impl NativeEngine {
    fn problems_of(&self, config: &Path, cancel: &Cancel) -> Result<Vec<Problem>, EngineError> {
        self.with_snapshot(config, |snapshot| {
            let Some(project) = project_of(snapshot, config) else {
                return Ok(Vec::new());
            };
            let names = json!({ "snapshot": snapshot["snapshot"], "project": project });
            self.diagnostics(names, None, cancel)
        })
    }

    /// Asks for the errors of one project in a snapshot, or of only some of its files.
    pub(super) fn diagnostics(
        &self,
        mut params: Value,
        files: Option<&[PathBuf]>,
        cancel: &Cancel,
    ) -> Result<Vec<Problem>, EngineError> {
        if let Some(files) = files {
            params["files"] = json!(files);
        }
        let mut problems = Vec::new();
        for method in ["getSyntacticDiagnostics", "getSemanticDiagnostics"] {
            let found = self.api.request(method, &params, cancel)?;
            problems.extend(problems::in_project(&found));
        }
        problems.sort_unstable();
        Ok(problems)
    }
}

fn place(position: &Position) -> Result<Value, EngineError> {
    let mut params = document(&position.file)?;
    let (Some(line), Some(character)) =
        (position.line.checked_sub(1), position.column.checked_sub(1))
    else {
        return Err(EngineError::InvalidPosition(
            "lines and columns start at 1".to_owned(),
        ));
    };
    params["position"] = json!({ "line": line, "character": character });
    Ok(params)
}

fn document(file: &Path) -> Result<Value, EngineError> {
    if !file.is_absolute() {
        return Err(EngineError::InvalidPosition(
            "the file path must be absolute".to_owned(),
        ));
    }
    Ok(json!({ "textDocument": { "uri": uri::from_path(file) } }))
}

fn change_type(kind: ChangeKind) -> u8 {
    match kind {
        ChangeKind::Created => 1,
        ChangeKind::Changed => 2,
        ChangeKind::Deleted => 3,
    }
}
