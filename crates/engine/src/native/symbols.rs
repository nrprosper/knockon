use std::fs;

use knockon_protocol::{Symbol, SymbolKind};
use serde_json::Value;

use super::answers::{items, location};

/// The server never sends more than this, so a full answer may have left some out.
pub const SERVER_LIMIT: usize = 256;

/// Turns the server's answer into symbols with the most likely ones first.
pub fn ranked(found: &Value, text: &str) -> Vec<Symbol> {
    let mut symbols: Vec<_> = items(found).filter_map(symbol).collect();
    // A file that belongs to two projects is reported twice.
    symbols.sort_by(|one, other| one.location.cmp(&other.location));
    symbols.dedup_by(|one, other| one.location == other.location);
    for group in symbols.chunk_by_mut(|one, other| one.location.file == other.location.file) {
        if group.iter().all(|symbol| symbol.kind != SymbolKind::Class) {
            continue;
        }
        let text = fs::read_to_string(&group[0].location.file).unwrap_or_default();
        let lines: Vec<_> = text.lines().collect();
        for symbol in group {
            fix_kind(&mut symbol.kind, &lines, symbol.location.line);
        }
    }
    symbols.sort_by_cached_key(|symbol| {
        (
            fit(&symbol.name, text),
            weight(symbol),
            is_test(symbol),
            symbol.name.len(),
            symbol.name.clone(),
        )
    });
    symbols
}

// The server calls `type Name = …` a class.
pub fn fix_kind(kind: &mut SymbolKind, lines: &[&str], line: u32) {
    let text = lines.get(line as usize - 1).copied().unwrap_or_default();
    let is_word = |wanted| text.split_whitespace().any(|word| word == wanted);
    if *kind == SymbolKind::Class && is_word("type") && !is_word("class") {
        *kind = SymbolKind::Type;
    }
}

fn symbol(found: &Value) -> Option<Symbol> {
    Some(Symbol {
        name: found["name"].as_str()?.to_owned(),
        kind: kind(&found["kind"]),
        container: found["containerName"]
            .as_str()
            .filter(|name| !name.is_empty())
            .map(str::to_owned),
        location: location(&found["location"])?,
    })
}

fn fit(name: &str, text: &str) -> u8 {
    let (small_name, small_text) = (name.to_lowercase(), text.to_lowercase());
    match () {
        () if name == text => 0,
        () if small_name == small_text => 1,
        () if name.starts_with(text) => 2,
        () if small_name.starts_with(&small_text) => 3,
        () if small_name.contains(&small_text) => 4,
        () => 5,
    }
}

// People look for classes and functions far more often than for a local variable.
fn weight(symbol: &Symbol) -> u8 {
    let is_inside = symbol.container.is_some();
    match symbol.kind {
        SymbolKind::Class | SymbolKind::Interface | SymbolKind::Enum | SymbolKind::Type => 0,
        SymbolKind::Function | SymbolKind::Method => 1,
        SymbolKind::Variable | SymbolKind::Module if !is_inside => 2,
        SymbolKind::Property => 3,
        _ => 4,
    }
}

fn is_test(symbol: &Symbol) -> bool {
    let name = symbol.location.file.file_name();
    name.and_then(|name| name.to_str())
        .is_some_and(|name| name.contains(".spec.") || name.contains(".test."))
}

// Numbers from the language server protocol.
pub fn kind(found: &Value) -> SymbolKind {
    match found.as_u64() {
        Some(2..=4) => SymbolKind::Module,
        Some(5) => SymbolKind::Class,
        Some(6 | 9) => SymbolKind::Method,
        Some(7 | 8 | 22) => SymbolKind::Property,
        Some(10) => SymbolKind::Enum,
        Some(11) => SymbolKind::Interface,
        Some(12) => SymbolKind::Function,
        Some(13 | 14) => SymbolKind::Variable,
        Some(26) => SymbolKind::Type,
        _ => SymbolKind::Other,
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn found(name: &str, kind: u8, container: Option<&str>, file: &str) -> Value {
        json!({
            "name": name, "kind": kind, "containerName": container,
            "location": { "uri": format!("file:///{file}"), "range": { "start": { "line": 0, "character": 0 } } },
        })
    }

    #[test]
    fn the_best_match_comes_first() {
        let answer = json!([
            found("user", 13, Some("place"), "a.ts"),
            found("findUser", 6, Some("Users"), "b.ts"),
            found("UserService", 5, None, "c.ts"),
            found("User", 5, None, "d.spec.ts"),
            found("User", 5, None, "e.ts"),
            found("User", 5, None, "e.ts"),
        ]);
        let files: Vec<_> = ranked(&answer, "User")
            .into_iter()
            .map(|symbol| symbol.location.file.to_string_lossy().into_owned())
            .collect();
        assert_eq!(files, ["/e.ts", "/d.spec.ts", "/a.ts", "/c.ts", "/b.ts"]);
    }
}
