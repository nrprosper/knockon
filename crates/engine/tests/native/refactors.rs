use std::fs;
use std::path::{Path, PathBuf};

use knockon_engine::native::NativeEngine;
use knockon_engine::{Cancel, CodeEngine, Position, TextEdit, Version};

use crate::support::start_in;

fn project(name: &str, config: &str, files: &[(&str, &str)]) -> (PathBuf, NativeEngine) {
    let root = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
    let _ = fs::remove_dir_all(&root);
    for (file, text) in files.iter().chain(&[("tsconfig.json", config)]) {
        let file = root.join(file);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, text).unwrap();
    }
    let engine = start_in(&root);
    (root, engine)
}

fn shown(root: &Path, edits: &[TextEdit]) -> Vec<String> {
    let edits = edits.iter().map(|edit| {
        let file = edit.start.file.strip_prefix(root).unwrap();
        let (line, column) = (edit.start.line, edit.start.column);
        format!("{}:{line}:{column} {}", file.display(), edit.text)
    });
    edits.collect()
}

const USER: &str = "export class User {\n  constructor(public email: string) {}\n}\n";
const MAIN: &str =
    "import { User } from './lib/user';\nconst { email } = new User('a');\nvoid email;\n";

#[test]
fn a_property_keeps_the_names_of_variables_that_hold_it() {
    let files = [("lib/user.ts", USER), ("main.ts", MAIN)];
    let (root, engine) = project("rename-property", "{}", &files);
    let position = Position {
        file: root.join("lib/user.ts"),
        line: 2,
        column: 22,
    };
    let edits = engine.rename(&position, "mail", &Cancel::default());
    let expected = ["lib/user.ts:2:22 mail", "main.ts:2:9 mail: email"];
    assert_eq!(shown(&root, &edits.unwrap()), expected);
}

#[test]
fn a_name_from_a_library_cannot_change() {
    let (root, engine) = project("rename-library", "{}", &[("a.ts", "parseInt('1');\n")]);
    let position = Position {
        file: root.join("a.ts"),
        line: 1,
        column: 1,
    };
    let edits = engine.rename(&position, "read", &Cancel::default());
    assert!(edits.is_ok_and(|edits| edits.is_empty()));
}

#[test]
fn imports_follow_a_moved_file() {
    let files = [("lib/user.ts", USER), ("main.ts", MAIN)];
    let (root, engine) = project("move-file", "{}", &files);
    let (from, to) = (root.join("lib/user.ts"), root.join("users/user.ts"));
    let edits = engine.move_file(&from, &to, &Cancel::default()).unwrap();
    assert_eq!(shown(&root, &edits), ["main.ts:1:23 ./users/user"]);
}

// Only the engine's copy has these options, so its places don't fit the file.
#[test]
fn a_config_that_the_engine_reads_differently_is_left_alone() {
    let config = r#"{ "compilerOptions": { "baseUrl": ".", "paths": { "@lib/*": ["lib/*"] } } }"#;
    let main = "import { User } from '@lib/user';\nvoid User;\n";
    let (root, engine) = project(
        "move-adjusted",
        config,
        &[("lib/user.ts", USER), ("main.ts", main)],
    );
    let (from, to) = (root.join("lib"), root.join("library"));
    let edits = engine.move_file(&from, &to, &Cancel::default()).unwrap();
    let is_code = |edit: &TextEdit| edit.start.file.ends_with("main.ts");
    assert!(edits.iter().all(is_code), "{:?}", shown(&root, &edits));
}

#[test]
fn a_file_that_only_exists_in_a_version_is_checked() {
    let (root, engine) = project("new-file", "{}", &[("lib/user.ts", USER)]);
    let file = root.join("other/new.ts");
    let mut version = Version::default();
    let text = "import { User } from '../lib/nowhere';\nvoid User;\n".to_owned();
    version.texts.insert(file.clone(), text);
    let problems = engine.problems_in(&version, &[file], &Cancel::default());
    let codes: Vec<_> = problems.unwrap().iter().map(|found| found.code).collect();
    assert_eq!(codes, [2307]);
}

// The engine gets a fixed list of files here, because both projects claim the folder.
#[test]
fn a_new_file_in_a_shared_folder_is_checked_too() {
    let files = [
        ("lib/tsconfig.json", "{}"),
        ("lib/user.ts", USER),
        ("main.ts", MAIN),
    ];
    let (root, engine) = project("new-shared-file", "{}", &files);
    let file = root.join("lib/new.ts");
    let mut version = Version::default();
    let text = "import { User } from './nowhere';\nvoid User;\n".to_owned();
    version.texts.insert(file.clone(), text);
    let problems = engine.problems_in(&version, &[file], &Cancel::default());
    let codes: Vec<_> = problems.unwrap().iter().map(|found| found.code).collect();
    assert_eq!(codes, [2307]);
}
