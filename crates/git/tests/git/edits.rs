use std::path::Path;

use knockon_git::{Edit, Edits, GitError, Replaced, Scope};

use crate::support::Sandbox;

fn is_code(file: &Path) -> bool {
    file.extension().is_some_and(|extension| extension == "ts")
}

fn edits(sandbox: &Sandbox, scope: Scope) -> Edits {
    let mut edits = sandbox.repository.edits(scope, &is_code).unwrap();
    edits.files.sort_by(|one, other| one.path.cmp(&other.path));
    edits
}

fn started() -> Sandbox {
    let sandbox = Sandbox::new();
    sandbox.write("a.ts", "1\n2\n3\n4\n");
    sandbox.write("b c é.ts", "old\n");
    sandbox.write("notes.md", "x\n");
    sandbox.commit_all("feat: start");
    sandbox
}

fn replaced(old: std::ops::Range<u32>, new: std::ops::Range<u32>) -> Replaced {
    Replaced { old, new }
}

#[test]
fn reads_both_versions_and_the_replaced_lines() {
    let sandbox = started();
    sandbox.write("a.ts", "0\n1\nTWO\n4\n5\n");
    sandbox.write("notes.md", "y\n");
    sandbox.write("new.ts", "n\nm\n");
    let found = edits(&sandbox, Scope::Uncommitted);
    assert_eq!((found.skipped, found.base.as_str()), (1, "the last commit"));
    let [a, new] = &found.files[..] else {
        panic!("{found:?}");
    };
    assert_eq!(a.old.as_deref(), Some("1\n2\n3\n4\n"));
    assert_eq!(a.new.as_deref(), Some("0\n1\nTWO\n4\n5\n"));
    let lines = [
        replaced(1..1, 1..2),
        replaced(2..4, 3..4),
        replaced(5..5, 5..6),
    ];
    assert_eq!(a.replaced, lines);
    assert_eq!((&new.old, &new.old_path), (&None, &None));
    assert_eq!(new.replaced, [replaced(1..1, 1..3)]);
}

#[test]
fn a_moved_and_a_deleted_file_keep_their_old_text() {
    let sandbox = started();
    std::fs::create_dir(sandbox.root.join("in")).unwrap();
    sandbox.git(&["mv", "a.ts", "in/a.ts"]);
    std::fs::remove_file(sandbox.root.join("b c é.ts")).unwrap();
    let found = edits(&sandbox, Scope::Uncommitted);
    let [deleted, moved] = &found.files[..] else {
        panic!("{found:?}");
    };
    assert_eq!(deleted.old.as_deref(), Some("old\n"));
    assert_eq!(deleted.new, None);
    assert_eq!(deleted.replaced, [replaced(1..2, 1..1)]);
    assert_eq!(moved.path, Path::new("in/a.ts"));
    assert_eq!(moved.old_path.as_deref(), Some(Path::new("a.ts")));
    assert_eq!(moved.old, moved.new);
}

#[test]
fn staged_edits_stand_alone() {
    let sandbox = started();
    sandbox.write("a.ts", "1\nstaged\n3\n4\n");
    sandbox.git(&["add", "a.ts"]);
    sandbox.write("a.ts", "above\n1\nstaged\n3\n4\n");
    sandbox.write("new.ts", "n\n");
    let found = edits(&sandbox, Scope::Staged);
    let expected = Edit {
        path: "a.ts".into(),
        old_path: Some("a.ts".into()),
        old: Some("1\n2\n3\n4\n".to_owned()),
        new: Some("1\nstaged\n3\n4\n".to_owned()),
        replaced: vec![replaced(2..3, 2..3)],
    };
    assert_eq!(found.files, [expected]);

    let file = Path::new("a.ts");
    let staged = sandbox.repository.staged_text(file);
    assert_eq!(staged.as_deref(), Some("1\nstaged\n3\n4\n"));
    let unstaged = sandbox.repository.unstaged_lines(file).unwrap();
    assert_eq!(unstaged, [replaced(1..1, 1..2)]);
    let unknown = sandbox.repository.staged_text(Path::new("new.ts"));
    assert_eq!(unknown, None);
}

#[test]
fn a_branch_is_compared_with_where_it_started() {
    let sandbox = started();
    sandbox.git(&["switch", "--quiet", "--create", "topic"]);
    sandbox.write("a.ts", "1\ntopic\n3\n4\n");
    sandbox.commit_all("feat: topic");
    sandbox.git(&["switch", "--quiet", "main"]);
    sandbox.write("b c é.ts", "later work on main\n");
    sandbox.commit_all("feat: later");
    sandbox.git(&["switch", "--quiet", "topic"]);
    sandbox.write("a.ts", "1\ntopic\n3\nfour\n");

    let found = edits(&sandbox, Scope::Branch);
    assert_eq!(found.base, "main");
    let [a] = &found.files[..] else {
        panic!("{found:?}");
    };
    assert_eq!(a.replaced, [replaced(2..3, 2..3), replaced(4..5, 4..5)]);
    let uncommitted = edits(&sandbox, Scope::Uncommitted);
    assert_eq!(uncommitted.files[0].replaced, [replaced(4..5, 4..5)]);
}

#[test]
fn everything_is_new_before_the_first_commit() {
    let sandbox = Sandbox::new();
    sandbox.write("a.ts", "1\n");
    sandbox.write("b.ts", "1\n");
    sandbox.git(&["add", "a.ts"]);
    let found = edits(&sandbox, Scope::Uncommitted);
    assert!(found.files.iter().all(|edit| edit.old_path.is_none()));
    assert_eq!((found.files.len(), found.base.as_str()), (2, "nothing"));
    assert_eq!(edits(&sandbox, Scope::Staged).files.len(), 1);
}

#[test]
fn a_missing_main_branch_is_explained() {
    let sandbox = started();
    sandbox.git(&["branch", "--move", "trunk"]);
    let refusal = sandbox.repository.edits(Scope::Branch, &is_code);
    assert!(matches!(refusal, Err(GitError::Refused(reason)) if reason.contains("no main branch")));
}
