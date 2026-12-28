use std::path::Path;

use crate::support::Sandbox;
use knockon_git::{GitError, Kind, LineKind, Side};

fn numbered(lines: std::ops::RangeInclusive<u32>) -> String {
    lines.map(|line| format!("line {line}\n")).collect()
}

#[test]
fn reads_every_kind_of_change() {
    let sandbox = Sandbox::new();
    for name in ["edited", "gone", "old name", "both"] {
        sandbox.write(name, &format!("{name}\n{}", numbered(1..=9)));
    }
    sandbox.commit_all("start");
    sandbox.write("edited", "new\n");
    std::fs::remove_file(sandbox.root.join("gone")).unwrap();
    sandbox.git(&["mv", "old name", "new name"]);
    sandbox.write("both", "staged\n");
    sandbox.git(&["add", "both"]);
    sandbox.write("both", "edited again\n");
    sandbox.write("folder/néw \"file\"\n.ts", "1\n");

    let status = sandbox.repository.status().unwrap();
    assert_eq!(status.head.branch.as_deref(), Some("main"));
    let mut seen: Vec<_> = status
        .changes
        .iter()
        .map(|change| {
            (
                change.path.to_str().unwrap(),
                change.staged,
                change.unstaged,
            )
        })
        .collect();
    seen.sort_by_key(|entry| entry.0);
    assert_eq!(
        seen,
        [
            ("both", Some(Kind::Modified), Some(Kind::Modified)),
            ("edited", None, Some(Kind::Modified)),
            ("folder/néw \"file\"\n.ts", None, Some(Kind::Untracked)),
            ("gone", None, Some(Kind::Deleted)),
            ("new name", Some(Kind::Renamed), None),
        ]
    );
    let original = sandbox.change("new name").original;
    assert_eq!(original.as_deref(), Some(Path::new("old name")));
}

#[test]
fn works_before_the_first_commit() {
    let sandbox = Sandbox::new();
    sandbox.write("a.ts", "1\n");

    let status = sandbox.repository.status().unwrap();
    assert_eq!(status.head.commit, None);
    assert_eq!(sandbox.repository.log("HEAD", 0, 10).unwrap(), []);
    let change = sandbox.change("a.ts");
    sandbox
        .repository
        .stage(std::slice::from_ref(&change))
        .unwrap();
    assert_eq!(sandbox.change("a.ts").staged, Some(Kind::Added));
    sandbox.repository.unstage(&[change]).unwrap();
    assert_eq!(sandbox.change("a.ts").staged, None);
}

#[test]
fn stages_and_unstages_without_touching_files() {
    let sandbox = Sandbox::new();
    sandbox.write("*.ts", "1\n");
    sandbox.write("b.ts", "1\n");
    sandbox.commit_all("start");
    sandbox.write("*.ts", "2\n");
    sandbox.write("b.ts", "2\n");

    // A name that looks like a pattern must match only itself.
    sandbox.repository.stage(&[sandbox.change("*.ts")]).unwrap();
    assert_eq!(sandbox.staged("*.ts"), "2\n");
    assert_eq!(sandbox.staged("b.ts"), "1\n");

    sandbox
        .repository
        .unstage(&[sandbox.change("*.ts")])
        .unwrap();
    assert_eq!(sandbox.staged("*.ts"), "1\n");
    assert_eq!(sandbox.read("*.ts"), "2\n");
}

#[test]
fn unstages_a_rename_completely() {
    let sandbox = Sandbox::new();
    sandbox.write("old", &numbered(1..=9));
    sandbox.commit_all("start");
    sandbox.git(&["mv", "old", "new"]);

    sandbox
        .repository
        .unstage(&[sandbox.change("new")])
        .unwrap();
    assert_eq!(sandbox.change("new").unstaged, Some(Kind::Untracked));
    assert_eq!(sandbox.change("old").unstaged, Some(Kind::Deleted));
}

#[test]
fn numbers_the_lines_of_a_diff() {
    let sandbox = Sandbox::new();
    sandbox.write("a.sql", "-- one\ntwo\nthree\n");
    sandbox.commit_all("start");
    // A removed SQL comment looks like a file header: `--- one`.
    sandbox.write("a.sql", "two\n++ new\nthree");

    let change = sandbox.change("a.sql");
    let diff = sandbox.repository.diff(&change, Side::Unstaged).unwrap();
    let seen: Vec<_> = diff.lines[diff.hunks[0].lines.clone()]
        .iter()
        .map(|line| {
            let text = String::from_utf8_lossy(diff.text_of(line)).into_owned();
            (line.kind, line.old, line.new, text)
        })
        .collect();
    let line = |kind, old, new, text: &str| (kind, old, new, text.to_owned());
    assert_eq!(
        seen,
        [
            line(LineKind::Hunk, None, None, "@@ -1,3 +1,3 @@"),
            line(LineKind::Removed, Some(1), None, "--- one"),
            line(LineKind::Context, Some(2), Some(1), " two"),
            line(LineKind::Removed, Some(3), None, "-three"),
            line(LineKind::Added, None, Some(2), "+++ new"),
            line(LineKind::Added, None, Some(3), "+three"),
            line(LineKind::Note, None, None, "\\ No newline at end of file"),
        ]
    );
    assert_eq!(diff.files[0].path, Path::new("a.sql"));
}

#[test]
fn shows_new_deleted_and_strangely_named_files() {
    let sandbox = Sandbox::new();
    sandbox.write("gone.ts", "1\n");
    sandbox.commit_all("start");
    std::fs::remove_file(sandbox.root.join("gone.ts")).unwrap();
    let strange = "a \"b\"\n.ts";
    sandbox.write(strange, "1\n2\n");
    sandbox.write("-x", "1\n");

    for (name, kind, lines) in [
        ("gone.ts", LineKind::Removed, 1),
        (strange, LineKind::Added, 2),
        ("-x", LineKind::Added, 1),
    ] {
        let change = sandbox.change(name);
        let diff = sandbox.repository.diff(&change, Side::Unstaged).unwrap();
        assert_eq!(diff.files[0].path, Path::new(name));
        let count = diff.lines.iter().filter(|line| line.kind == kind).count();
        assert_eq!(count, lines, "{name}");
    }
}

#[test]
fn stages_one_hunk_and_takes_it_back() {
    let sandbox = Sandbox::new();
    let before = numbered(1..=30);
    sandbox.write("a b.ts", &before);
    sandbox.commit_all("start");
    let first = before.replace("line 2\n", "first  \n");
    let both = first.replace("line 28\n", "second\nextra\n");
    let second = before.replace("line 28\n", "second\nextra\n");
    sandbox.write("a b.ts", &both);

    let repository = &sandbox.repository;
    let diff = repository
        .diff(&sandbox.change("a b.ts"), Side::Unstaged)
        .unwrap();
    assert_eq!(diff.hunks.len(), 2);
    repository.stage_hunk(&diff, 1).unwrap();
    assert_eq!(sandbox.staged("a b.ts"), second);

    // The old diff still works for the other hunk.
    repository.stage_hunk(&diff, 0).unwrap();
    assert_eq!(sandbox.staged("a b.ts"), both);

    let staged = repository
        .diff(&sandbox.change("a b.ts"), Side::Staged)
        .unwrap();
    repository.unstage_hunk(&staged, 1).unwrap();
    assert_eq!(sandbox.staged("a b.ts"), first);
    assert_eq!(sandbox.read("a b.ts"), both);
}

#[test]
fn refuses_a_hunk_that_no_longer_fits() {
    let sandbox = Sandbox::new();
    sandbox.write("a.ts", &numbered(1..=9));
    sandbox.commit_all("start");
    sandbox.write("a.ts", &numbered(1..=9).replace("line 5", "five"));
    let change = sandbox.change("a.ts");
    let diff = sandbox.repository.diff(&change, Side::Unstaged).unwrap();
    sandbox.repository.stage_hunk(&diff, 0).unwrap();

    let again = sandbox.repository.stage_hunk(&diff, 0);
    assert!(matches!(again, Err(GitError::Refused(_))));
}

#[test]
fn finds_the_place_to_open_in_an_editor() {
    let sandbox = Sandbox::new();
    sandbox.write("a.ts", &numbered(1..=30));
    sandbox.commit_all("start");
    sandbox.write(
        "a.ts",
        &numbered(1..=30)
            .replace("line 2\n", "")
            .replace("line 28\n", "x\n"),
    );
    let change = sandbox.change("a.ts");
    let diff = sandbox.repository.diff(&change, Side::Unstaged).unwrap();

    let line_with = |text: &[u8]| {
        let mut lines = diff.lines.iter();
        lines.position(|line| diff.text_of(line) == text).unwrap()
    };
    assert_eq!(diff.new_line_near(line_with(b"+x")), Some(27));
    // The removed line 2 is gone, so the next line is the closest.
    assert_eq!(diff.new_line_near(line_with(b"-line 2")), Some(2));
    assert_eq!(diff.hunk_at(line_with(b"+x")), Some(1));
}

#[test]
fn shows_both_sides_of_a_conflict() {
    let sandbox = Sandbox::new();
    sandbox.write("a.ts", "1\n");
    sandbox.commit_all("start");
    sandbox.git(&["switch", "--quiet", "--create", "other"]);
    sandbox.write("a.ts", "theirs\n");
    sandbox.commit_all("theirs");
    sandbox.git(&["switch", "--quiet", "main"]);
    sandbox.write("a.ts", "ours\n");
    sandbox.commit_all("ours");
    let merge = std::process::Command::new("git")
        .arg("-C")
        .arg(&sandbox.root)
        .args(["merge", "--quiet", "other"])
        .output()
        .unwrap();
    assert!(!merge.status.success());

    let change = sandbox.change("a.ts");
    assert!(change.is_conflict);
    let diff = sandbox.repository.diff(&change, Side::Unstaged).unwrap();
    let added = |line: &&knockon_git::Line| line.kind == LineKind::Added;
    let numbers: Vec<_> = diff
        .lines
        .iter()
        .filter(added)
        .map(|line| line.new)
        .collect();
    // The three conflict markers, "ours" and "theirs".
    assert_eq!(numbers, [Some(1), Some(2), Some(3), Some(4), Some(5)]);
    assert!(sandbox.repository.stage_hunk(&diff, 0).is_err());
}
