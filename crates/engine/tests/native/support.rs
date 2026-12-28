use std::fs;
use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};

use knockon_engine::native::NativeEngine;
use knockon_engine::{Position, is_skipped};
use knockon_protocol::{Location, Problem};
use serde_json::Value;

pub fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures")
        .join(name)
        .canonicalize()
        .unwrap()
}

pub fn root() -> PathBuf {
    fixture("nest-sample")
}

pub fn start_in(root: &Path) -> NativeEngine {
    let executable = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/engine/tsc");
    assert!(executable.exists(), "run scripts/fetch-engine.sh first");
    NativeEngine::start(&executable, root, &(Box::new(|_, _| {}) as _)).unwrap()
}

/// The answers written by hand under one key of `expected.json`.
pub fn expected(key: &str) -> Vec<Value> {
    let text = std::fs::read_to_string(root().join("expected.json")).unwrap();
    let mut expected: Value = serde_json::from_str(&text).unwrap();
    expected[key].as_array_mut().unwrap().split_off(0)
}

pub fn strings(list: &Value) -> Vec<String> {
    let items = list.as_array().unwrap().iter();
    items
        .map(|item| item.as_str().unwrap().to_owned())
        .collect()
}

/// Finds a name on a line given as `file:line`.
pub fn position_of(symbol: &str, place: &str) -> Position {
    let (file, line) = place.split_once(':').unwrap();
    let file = root().join(file);
    let line: u32 = line.parse().unwrap();
    let text = std::fs::read_to_string(&file).unwrap();
    let name = symbol.rsplit('.').next().unwrap();
    let text = text.lines().nth(line as usize - 1).unwrap();
    Position {
        file,
        line,
        column: u32::try_from(text.find(name).unwrap() + 1).unwrap(),
    }
}

pub fn short(root: &Path, place: &Location) -> String {
    let file = place.file.strip_prefix(root).unwrap();
    format!("{}:{}", file.display(), place.line)
}

/// A copy of the sample app that a test may change.
pub fn copy(name: &str) -> PathBuf {
    let copy = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
    let _ = fs::remove_dir_all(&copy);
    copy_directory(&root(), &copy);
    symlink(root().join("node_modules"), copy.join("node_modules")).unwrap();
    copy
}

fn copy_directory(from: &Path, to: &Path) {
    fs::create_dir_all(to).unwrap();
    for entry in fs::read_dir(from).unwrap().map(Result::unwrap) {
        let target = to.join(entry.file_name());
        if entry.file_type().unwrap().is_file() {
            fs::copy(entry.path(), target).unwrap();
        } else if !is_skipped(&entry.file_name().to_string_lossy()) {
            copy_directory(&entry.path(), &target);
        }
    }
}

pub fn labels(root: &Path, problems: &[Problem]) -> Vec<String> {
    let mut labels: Vec<_> = problems
        .iter()
        .map(|problem| format!("{} TS{}", short(root, &problem.start), problem.code))
        .collect();
    labels.sort();
    labels
}
