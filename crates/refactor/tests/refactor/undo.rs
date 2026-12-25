use std::fs;
use std::os::unix::fs::PermissionsExt;

use knockon_refactor::RefactorError;

use crate::support::{Sample, refusal};

fn sample(name: &str) -> Sample {
    let main = "import { a } from './lib/a';\nvoid a;\n";
    Sample::with(
        name,
        &[("lib/a.ts", "export const a = 1;\n"), ("main.ts", main)],
    )
}

fn refused(result: Result<(), RefactorError>) -> String {
    result.unwrap_err().to_string()
}

#[test]
fn the_last_ones_are_undone_first() {
    let sample = sample("undo-order");
    let states = [("a", "b"), ("b", "c")].map(|(old, new)| {
        let before = sample.files();
        let plan = sample
            .rename("lib/a.ts", &format!("const |{old}"), new)
            .unwrap();
        sample.apply(&plan).unwrap();
        before
    });
    for before in states.iter().rev() {
        let undo = sample.history.undo().unwrap();
        assert!(undo.title.starts_with("Undo rename "), "{}", undo.title);
        sample.apply(&undo).unwrap();
        assert_eq!(sample.files(), *before);
    }
    assert!(refusal(sample.history.undo()).contains("no refactoring to undo"));
}

#[test]
fn a_file_that_was_edited_since_the_preview_is_left_alone() {
    let sample = sample("undo-edited");
    let plan = sample.rename("lib/a.ts", "const |a", "b").unwrap();
    sample.write("main.ts", "// Mine\n");
    let before = sample.files();
    let reason = refused(sample.apply(&plan));
    assert_eq!(
        reason,
        "main.ts was edited in the meantime. Nothing was changed"
    );
    assert_eq!(sample.files(), before);
    assert!(sample.history.undo().is_err());
}

#[test]
fn an_undo_never_throws_later_edits_away() {
    let sample = sample("undo-later");
    let plan = sample.rename("lib/a.ts", "const |a", "b").unwrap();
    sample.apply(&plan).unwrap();
    sample.write("main.ts", "// Mine\n");
    let reason = refused(sample.apply(&sample.history.undo().unwrap()));
    assert!(reason.starts_with("main.ts was edited"), "{reason}");
    assert_eq!(sample.read("lib/a.ts"), "export const b = 1;\n");
}

#[test]
fn a_write_that_fails_halfway_is_taken_back() {
    let sample = sample("undo-halfway");
    let plan = sample.move_file("lib/a.ts", "locked/a.ts").unwrap();
    let before = sample.files();
    let locked = sample.root.join("locked");
    fs::create_dir(&locked).unwrap();
    fs::set_permissions(&locked, fs::Permissions::from_mode(0o500)).unwrap();
    let result = sample.apply(&plan);
    fs::remove_dir(&locked).unwrap();
    assert!(result.is_err());
    assert_eq!(sample.files(), before);
    assert!(refusal(sample.history.undo()).contains("no refactoring"));
}

#[test]
fn a_file_keeps_its_permissions() {
    let sample = sample("undo-permissions");
    let main = sample.root.join("main.ts");
    fs::set_permissions(&main, fs::Permissions::from_mode(0o755)).unwrap();
    let plan = sample.rename("lib/a.ts", "const |a", "b").unwrap();
    sample.apply(&plan).unwrap();
    assert_eq!(
        fs::metadata(&main).unwrap().permissions().mode() & 0o777,
        0o755
    );
}

#[test]
fn the_history_is_private_and_can_be_unreadable() {
    let sample = sample("undo-history");
    let plan = sample.rename("lib/a.ts", "const |a", "b").unwrap();
    sample.apply(&plan).unwrap();
    let file = sample.root.with_extension("history");
    assert_eq!(
        fs::metadata(&file).unwrap().permissions().mode() & 0o777,
        0o600
    );
    fs::write(&file, "something else").unwrap();
    assert!(refusal(sample.history.undo()).contains("no refactoring"));
}

#[test]
fn nothing_is_written_that_cant_be_undone() {
    let sample = sample("undo-impossible");
    let plan = sample.rename("lib/a.ts", "const |a", "b").unwrap();
    let before = sample.files();
    // A folder in its place keeps the history from being saved.
    let blocked = sample.root.with_extension("new");
    fs::create_dir(&blocked).unwrap();
    let result = sample.apply(&plan);
    fs::remove_dir(&blocked).unwrap();
    let reason = refused(result);
    assert!(reason.contains("Undo can't be prepared"), "{reason}");
    assert_eq!(sample.files(), before);
}
