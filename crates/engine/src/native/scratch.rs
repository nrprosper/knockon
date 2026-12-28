use std::collections::HashMap;
use std::path::Path;
use std::sync::Mutex;

use serde_json::{Value, json};

use super::declarations;
use super::engine::lock;
use super::rpc::Rpc;
use crate::{Cancel, Declaration, EngineError};

/// Documents that stay open for reading texts that aren't on disk.
///
/// Opening one makes the server look through every project, but changing its text is quick.
#[derive(Default)]
pub struct Scratch {
    /// How often each document was changed, by language.
    versions: Mutex<HashMap<&'static str, u32>>,
}

impl Scratch {
    /// Opens the common document. Before the projects are loaded this takes no time.
    pub fn prepare(&self, server: &Rpc) -> Result<(), EngineError> {
        let typescript = Path::new("a.ts");
        self.read(server, &[(typescript, "")], &Cancel::default())?;
        Ok(())
    }

    pub fn read(
        &self,
        server: &Rpc,
        texts: &[(&Path, &str)],
        cancel: &Cancel,
    ) -> Result<Vec<Vec<Declaration>>, EngineError> {
        let mut versions = lock(&self.versions);
        let mut found = Vec::with_capacity(texts.len());
        for (file, text) in texts {
            let language = language(file);
            let document = json!({ "textDocument": { "uri": uri(language) } });
            replace(server, &mut versions, language, text)?;
            let symbols = server.request("textDocument/documentSymbol", &document, cancel);
            found.push(symbols.map(|symbols| declarations::read(&symbols, text)));
        }
        // What is left in a document would show up in searches.
        let languages: Vec<_> = versions.keys().copied().collect();
        for language in languages {
            replace(server, &mut versions, language, "")?;
        }
        found.into_iter().collect()
    }
}

fn replace(
    server: &Rpc,
    versions: &mut HashMap<&'static str, u32>,
    language: &'static str,
    text: &str,
) -> Result<(), EngineError> {
    let version = versions.entry(language).or_default();
    *version += 1;
    let mut document = json!({ "uri": uri(language), "version": *version });
    if *version > 1 {
        let changes = json!([{ "text": text }]);
        let params = json!({ "textDocument": document, "contentChanges": changes });
        return server.notify("textDocument/didChange", &params);
    }
    document["languageId"] = json!(language);
    document["text"] = json!(text);
    server.notify("textDocument/didOpen", &json!({ "textDocument": document }))
}

// Not a path, so such a text never shows up among the files of the project.
fn uri(language: &str) -> Value {
    json!(format!("untitled:knockon-{language}"))
}

// Plain JavaScript is read as TypeScript, because only its structure matters.
fn language(file: &Path) -> &'static str {
    match file.extension().and_then(|extension| extension.to_str()) {
        Some("tsx" | "jsx") => "typescriptreact",
        _ => "typescript",
    }
}
