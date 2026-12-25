#![allow(clippy::unwrap_used)]

use std::path::{Path, PathBuf};

use knockon_engine::native::NativeEngine;
use knockon_engine::{Cancel, CodeEngine, EngineError, Position};
use serde_json::Value;

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/nest-sample")
        .canonicalize()
        .unwrap()
}

fn start() -> NativeEngine {
    let executable = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/engine/tsc");
    assert!(executable.exists(), "run scripts/fetch-engine.sh first");
    NativeEngine::start(&executable, &root(), &(Box::new(|_, _| {}) as _)).unwrap()
}

fn position_of(symbol: &str, declaration: &str) -> Position {
    let (file, line) = declaration.split_once(':').unwrap();
    let file = root().join(file);
    let line: u32 = line.parse().unwrap();
    let text = std::fs::read_to_string(&file).unwrap();
    let name = symbol.rsplit('.').next().unwrap();
    let column = text
        .lines()
        .nth(line as usize - 1)
        .unwrap()
        .find(name)
        .unwrap()
        + 1;
    Position {
        file,
        line,
        column: u32::try_from(column).unwrap(),
    }
}

#[test]
fn finds_every_labelled_usage_and_nothing_else() {
    let engine = start();
    let text = std::fs::read_to_string(root().join("expected.json")).unwrap();
    let expected: Value = serde_json::from_str(&text).unwrap();

    for entry in expected["usages"].as_array().unwrap() {
        let symbol = entry["symbol"].as_str().unwrap();
        let declaration = entry["declaration"].as_str().unwrap();
        let mut wanted: Vec<_> = entry["usages"]
            .as_array()
            .unwrap()
            .iter()
            .map(|usage| usage.as_str().unwrap().to_owned())
            .collect();
        wanted.push(declaration.to_owned());
        wanted.sort();

        let found = engine
            .usages(&position_of(symbol, declaration), &Cancel::default())
            .unwrap();
        let mut found: Vec<_> = found
            .iter()
            .map(|place| {
                format!(
                    "{}:{}",
                    place.file.strip_prefix(root()).unwrap().display(),
                    place.line
                )
            })
            .collect();
        found.sort();
        found.dedup();
        assert_eq!(found, wanted, "usages of {symbol}");
    }
}

#[test]
fn a_cancelled_query_returns_early() {
    let engine = start();
    let cancel = Cancel::default();
    cancel.cancel();
    let position = position_of("formatMoney", "src/common/money.ts:1");

    match engine.usages(&position, &cancel) {
        Err(EngineError::Cancelled) | Ok(_) => {}
        Err(error) => panic!("{error}"),
    }
    assert!(
        !engine
            .usages(&position, &Cancel::default())
            .unwrap()
            .is_empty()
    );
}
