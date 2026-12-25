use std::path::Path;

use knockon_protocol::{OutlineSymbol, SymbolKind};
use serde_json::Value;

use super::answers::{items, number};
use super::symbols::{fix_kind, kind};
use crate::{Declaration, Role};

const TESTS: [&str; 6] = ["describe", "it", "test", "suite", "context", "specify"];

/// Reads what a file declares, from top to bottom.
pub fn read(found: &Value, text: &str) -> Vec<Declaration> {
    let mut declarations = Vec::new();
    add(found, None, 0, &mut declarations);
    let lines: Vec<_> = text.lines().collect();
    for Declaration { symbol, .. } in &mut declarations {
        fix_kind(&mut symbol.kind, &lines, symbol.line);
    }
    declarations
}

fn add(found: &Value, parent_line: Option<u32>, depth: u32, declarations: &mut Vec<Declaration>) {
    for item in items(found) {
        let (start, range) = (&item["selectionRange"]["start"], &item["range"]);
        let (Some(name), Some(line), Some(column), Some(first), Some(last)) = (
            item["name"].as_str(),
            number(&start["line"]),
            number(&start["character"]),
            number(&range["start"]["line"]),
            number(&range["end"]["line"]),
        ) else {
            continue;
        };
        // What a decorator above a class contains isn't part of the class.
        if parent_line.is_some_and(|parent| line < parent) {
            continue;
        }
        let kind = kind(&item["kind"]);
        // Tests are named after their description: `it('works') callback`.
        let test = name.strip_suffix(" callback");
        declarations.push(Declaration {
            symbol: OutlineSymbol {
                name: test.unwrap_or(name).to_owned(),
                kind,
                line: line + 1,
                column: column + 1,
                depth,
            },
            lines: first + 1..last + 2,
            role: test.map_or(Role::Symbol, role),
        });
        // Variables inside a function are details that would hide the structure.
        let has_members = matches!(
            kind,
            SymbolKind::Class | SymbolKind::Interface | SymbolKind::Enum | SymbolKind::Module
        );
        if has_members {
            add(&item["children"], Some(line), depth + 1, declarations);
        } else if test.is_some() {
            let tests = items(&item["children"]).filter(|child| {
                let name = child["name"].as_str();
                name.is_some_and(|name| name.ends_with(" callback"))
            });
            let tests = Value::Array(tests.cloned().collect());
            add(&tests, Some(line), depth + 1, declarations);
        }
    }
}

// Also with a modifier, as in `it.skip('works')`.
fn role(call: &str) -> Role {
    let end = call.find(|letter: char| !letter.is_alphanumeric());
    if TESTS.contains(&&call[..end.unwrap_or(call.len())]) {
        Role::Test
    } else {
        Role::Callback
    }
}

/// How the server calls the language of a file.
pub fn language(file: &Path) -> &'static str {
    match file.extension().and_then(|extension| extension.to_str()) {
        Some("tsx") => "typescriptreact",
        Some("jsx") => "javascriptreact",
        Some("js" | "mjs" | "cjs") => "javascript",
        _ => "typescript",
    }
}
