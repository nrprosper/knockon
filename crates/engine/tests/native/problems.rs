use std::fs;
use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};

use knockon_engine::native::NativeEngine;
use knockon_engine::{Cancel, ChangeKind, CodeEngine, FileChange, is_skipped};
use knockon_protocol::Problem;

use crate::support::{expected, root, short, start_in, strings};

// The labels use the numbers of TypeScript 5.9. TypeScript 7 gives this one another number.
const NUMBERED_DIFFERENTLY: (&str, &str) = ("users.ts:11 TS2345", "users.ts:11 TS2741");

/// A copy of the sample app that a test may change.
fn copy(name: &str) -> PathBuf {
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

fn labels(root: &Path, problems: &[Problem]) -> Vec<String> {
    let mut labels: Vec<_> = problems
        .iter()
        .map(|problem| format!("{} TS{}", short(root, &problem.start), problem.code))
        .collect();
    labels.sort();
    labels
}

fn everywhere(engine: &NativeEngine, root: &Path) -> Vec<String> {
    let mut all = Vec::new();
    let mut last = (0, 1);
    engine
        .all_problems(&Cancel::default(), &mut |found, checked, total| {
            all.extend(found);
            last = (checked, total);
        })
        .unwrap();
    assert_eq!(last.0, last.1);
    labels(root, &all)
}

#[test]
fn a_change_reports_every_labelled_error_and_nothing_else() {
    let root = copy("changed-app");
    let engine = start_in(&root);
    assert_eq!(everywhere(&engine, &root), [""; 0]);

    for change in expected("changes") {
        let name = change["name"].as_str().unwrap();
        let file = root.join(change["file"].as_str().unwrap());
        let original = fs::read_to_string(&file).unwrap();
        let (old, new) = (
            change["replace"].as_str().unwrap(),
            change["with"].as_str().unwrap(),
        );
        assert!(original.contains(old));
        let write = |text: &str| {
            fs::write(&file, text).unwrap();
            let kind = ChangeKind::Changed;
            let file = file.clone();
            engine.files_changed(&[FileChange { file, kind }]).unwrap();
        };
        write(&original.replacen(old, new, 1));

        let breaks: Vec<_> = strings(&change["breaks"])
            .iter()
            .map(|label| label.replace(NUMBERED_DIFFERENTLY.0, NUMBERED_DIFFERENTLY.1))
            .collect();
        let mut files: Vec<_> = breaks.iter().map(|line| line.split(':').next()).collect();
        files.dedup();
        let mut found = Vec::new();
        for file in files.into_iter().flatten() {
            let file = root.join(file);
            found.extend(engine.problems(&file, &Cancel::default()).unwrap());
        }
        assert_eq!(labels(&root, &found), breaks, "{name}, file by file");
        assert_eq!(everywhere(&engine, &root), breaks, "{name}, all at once");
        write(&original);
    }
    assert_eq!(everywhere(&engine, &root), [""; 0]);
}

#[test]
fn both_ways_to_check_describe_an_error_alike() {
    let root = Path::new(env!("CARGO_TARGET_TMPDIR")).join("nested-error");
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(&root).unwrap();
    fs::write(root.join("tsconfig.json"), "{}").unwrap();
    let file = root.join("a.ts");
    let text = "type Shape = { a: { b: number } };\nconst c = { a: { b: '' } };\nexport const s: Shape = c;\nconst broken = ;\n";
    fs::write(&file, text).unwrap();
    let engine = start_in(&root);

    let mut one = engine.problems(&file, &Cancel::default()).unwrap();
    one.sort_unstable();
    let mut all = Vec::new();
    engine
        .all_problems(&Cancel::default(), &mut |found, _, _| all.extend(found))
        .unwrap();
    assert_eq!(one, all);
    assert_eq!(labels(&root, &one), ["a.ts:3 TS2322", "a.ts:4 TS1109"]);
    assert!(one[0].message.contains("\n  The types of 'a.b'"));
}

#[test]
fn only_code_that_exists_is_checked() {
    let engine = start_in(&root());
    for file in ["package.json", "src/deleted.ts"] {
        let found = engine.problems(&root().join(file), &Cancel::default());
        assert!(found.unwrap().is_empty());
    }
}

#[test]
fn the_projects_own_typescript_confirms_errors_and_writes_nothing() {
    let root = copy("confirmed-app");
    let file = root.join("src/modules/users/entities/user.ts");
    let text = fs::read_to_string(&file).unwrap();
    fs::write(&file, text.replace("email: string;", "address: string;")).unwrap();
    let engine = start_in(&root);
    assert_eq!(engine.other_typescript().as_deref(), Some("5.9.3"));

    let service = root.join("src/modules/users/services/users.ts");
    let before = names_in(&root);
    let answer = engine
        .confirm(std::slice::from_ref(&service), &Cancel::default())
        .unwrap();
    assert_eq!(names_in(&root), before);
    assert_eq!((answer.typescript.as_str(), answer.reason), ("5.9.3", None));
    assert_eq!(answer.files, [service]);
    let wanted = [
        "src/modules/users/services/users.ts:11 TS2345",
        "src/modules/users/services/users.ts:12 TS2741",
        "src/modules/users/services/users.ts:22 TS2339",
    ];
    assert_eq!(labels(&root, &answer.problems), wanted);
}

fn names_in(directory: &Path) -> Vec<PathBuf> {
    let mut names = Vec::new();
    for entry in fs::read_dir(directory).unwrap().map(Result::unwrap) {
        if entry.file_type().unwrap().is_dir() {
            names.extend(names_in(&entry.path()));
        }
        names.push(entry.path());
    }
    names.sort();
    names
}
