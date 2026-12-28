use knockon_engine::{Cancel, CodeEngine};
use knockon_protocol::SymbolKind;

use crate::support::{expected, root, short, start_in, strings};

fn word(kind: SymbolKind) -> String {
    format!("{kind:?}").to_lowercase()
}

#[test]
fn finds_symbols_by_name() {
    let engine = start_in(&root());
    for entry in expected("symbols") {
        let text = entry["text"].as_str().unwrap();
        let found = engine.symbols(text, &Cancel::default()).unwrap();
        assert!(!found.is_partial);
        let mut found: Vec<_> = found
            .symbols
            .iter()
            .map(|symbol| {
                let container = symbol.container.as_ref();
                let container = container.map_or(String::new(), |name| format!("{name}."));
                let place = short(&root(), &symbol.location);
                format!("{} {container}{} {place}", word(symbol.kind), symbol.name)
            })
            .collect();
        found.sort();
        assert_eq!(found, strings(&entry["finds"]), "symbols like {text}");
    }
}

#[test]
fn outlines_what_a_file_declares() {
    let engine = start_in(&root());
    for entry in expected("outlines") {
        let file = entry["file"].as_str().unwrap();
        let found = engine
            .outline(&root().join(file), &Cancel::default())
            .unwrap();
        let found: Vec<_> = found
            .iter()
            .map(|symbol| {
                let indent = "  ".repeat(symbol.depth as usize);
                format!(
                    "{indent}{} {}:{}",
                    word(symbol.kind),
                    symbol.name,
                    symbol.line
                )
            })
            .collect();
        assert_eq!(found, strings(&entry["holds"]), "outline of {file}");
    }
}

#[test]
fn a_type_is_not_called_a_class() {
    let root = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("kinds");
    std::fs::create_dir_all(&root).unwrap();
    std::fs::write(root.join("tsconfig.json"), "{}").unwrap();
    let text = "export type Shape = { size: number };\nexport class Square {}\n";
    std::fs::write(root.join("shape.ts"), text).unwrap();
    let engine = start_in(&root);

    let outline = engine
        .outline(&root.join("shape.ts"), &Cancel::default())
        .unwrap();
    let kinds: Vec<_> = outline.iter().map(|symbol| symbol.kind).collect();
    assert_eq!(kinds, [SymbolKind::Type, SymbolKind::Class]);
    let found = engine.symbols("Shape", &Cancel::default()).unwrap();
    assert_eq!(found.symbols[0].kind, SymbolKind::Type);
}
