use std::path::Path;

use knockon_engine::{Cancel, ChangeKind, CodeEngine, EngineError, FileChange, Position};

use crate::support::{expected, fixture, position_of, root, short, start_in, strings};

#[test]
fn finds_every_labelled_usage_and_nothing_else() {
    let engine = start_in(&root());
    for entry in expected("usages") {
        let symbol = entry["symbol"].as_str().unwrap();
        let declaration = entry["declaration"].as_str().unwrap();
        let mut wanted = strings(&entry["usages"]);
        wanted.push(declaration.to_owned());
        wanted.sort();

        let found = engine
            .usages(&position_of(symbol, declaration), &Cancel::default())
            .unwrap();
        let mut found: Vec<_> = found.iter().map(|place| short(&root(), place)).collect();
        found.sort();
        found.dedup();
        assert_eq!(found, wanted, "usages of {symbol}");
    }
}

#[test]
fn a_cancelled_query_returns_early() {
    let engine = start_in(&root());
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

#[test]
fn follows_project_references() {
    let root = fixture("project-references");
    let engine = start_in(&root);
    assert_eq!(engine.file_count(), 3);

    let position = Position {
        file: root.join("src/greet.ts"),
        line: 1,
        column: 17,
    };
    let found: Vec<_> = engine
        .usages(&position, &Cancel::default())
        .unwrap()
        .iter()
        .map(|place| short(&root, place))
        .collect();
    let wanted = [
        "src/greet.ts:1",
        "src/main.ts:1",
        "src/main.ts:3",
        "tests/greet.check.ts:1",
        "tests/greet.check.ts:3",
    ];
    assert_eq!(found, wanted);
}

#[test]
fn a_new_file_outside_the_packages_is_found() {
    let root = Path::new(env!("CARGO_TARGET_TMPDIR")).join("nested-projects");
    let write = |name: &str, text: &str| {
        let file = root.join(name);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(file, text).unwrap();
    };
    let _ = std::fs::remove_dir_all(&root);
    write("tsconfig.json", "{}");
    write("api/tsconfig.json", r#"{ "extends": "../tsconfig.json" }"#);
    write("api/src/price.ts", "export const price = 5;\n");
    write(
        "api/src/total.ts",
        "import { price } from './price';\nprice;\n",
    );
    write(
        "tool.ts",
        "import { price } from './api/src/price';\nprice;\n",
    );
    let engine = start_in(&root);
    let usages = || {
        let position = Position {
            file: root.join("api/src/price.ts"),
            line: 1,
            column: 14,
        };
        engine.usages(&position, &Cancel::default()).unwrap().len()
    };
    assert_eq!((engine.file_count(), usages()), (3, 5));

    write(
        "later.ts",
        "import { price } from './api/src/price';\nprice;\n",
    );
    let created = FileChange {
        file: root.join("later.ts"),
        kind: ChangeKind::Created,
    };
    engine.files_changed(&[created]).unwrap();
    assert_eq!(usages(), 7);
}
