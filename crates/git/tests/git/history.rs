use std::os::unix::fs::PermissionsExt;
use std::path::Path;

use crate::support::Sandbox;
use knockon_git::{GitError, Place};

#[test]
fn reads_history_in_pages() {
    let sandbox = Sandbox::new();
    for number in 1..=5 {
        sandbox.write("a.ts", &format!("{number}\n"));
        sandbox.commit_all(&format!("change {number}"));
    }
    sandbox.git(&["tag", "v1"]);

    let page = sandbox.repository.log("HEAD", 0, 2).unwrap();
    let subjects: Vec<_> = page.iter().map(|commit| commit.subject.as_str()).collect();
    assert_eq!(subjects, ["change 5", "change 4"]);
    assert_eq!(page[0].author, "Ada");
    assert_eq!(page[0].time, 1_767_323_045);
    assert_eq!(page[0].names, ["main", "tag: v1"]);

    let last = sandbox.repository.log("main", 4, 2).unwrap();
    assert_eq!(last.len(), 1);
    assert_eq!(last[0].subject, "change 1");
}

#[test]
fn shows_a_commit_with_its_message_and_changes() {
    let sandbox = Sandbox::new();
    sandbox.write("a.ts", "1\n");
    sandbox.write("b.ts", "1\n");
    sandbox.commit_all("start");
    sandbox.write("a.ts", "2\n");
    sandbox.write("b.ts", "2\n");
    sandbox.commit_all("subject\n\nbody line\n");

    let detail = sandbox.repository.show("HEAD").unwrap();
    assert_eq!(detail.commit.subject, "subject");
    assert_eq!(detail.message, "subject\n\nbody line");
    let paths: Vec<_> = detail.diff.files.iter().map(|file| &file.path).collect();
    assert_eq!(paths, [Path::new("a.ts"), Path::new("b.ts")]);
    let second = &detail.diff.hunks[1];
    assert_eq!(
        detail.diff.file_at(second.lines.start).unwrap().path,
        Path::new("b.ts")
    );
}

#[test]
fn commits_and_reports_a_failing_hook() {
    let sandbox = Sandbox::new();
    sandbox.write("a.ts", "1\n");
    sandbox.git(&["add", "a.ts"]);
    let hash = sandbox.repository.commit("first\n\n# kept\n").unwrap();
    assert!(sandbox.git(&["rev-parse", "HEAD"]).starts_with(&hash));
    let message = sandbox.git(&["log", "-1", "--format=%B"]);
    assert_eq!(message.trim(), "first\n\n# kept");

    let hook = sandbox.root.join(".git/hooks/pre-commit");
    std::fs::create_dir_all(hook.parent().unwrap()).unwrap();
    std::fs::write(&hook, "#!/bin/sh\necho 'lint failed'\nexit 1\n").unwrap();
    std::fs::set_permissions(&hook, std::fs::Permissions::from_mode(0o755)).unwrap();
    sandbox.write("a.ts", "2\n");
    sandbox.git(&["add", "a.ts"]);
    match sandbox.repository.commit("second") {
        Err(GitError::Refused(reason)) => assert_eq!(reason, "lint failed"),
        other => panic!("{other:?}"),
    }
}

#[test]
fn refuses_an_empty_commit() {
    let sandbox = Sandbox::new();
    sandbox.write("a.ts", "1\n");
    sandbox.commit_all("start");
    assert!(sandbox.repository.commit("nothing").is_err());
}

#[test]
fn lists_branches_with_their_distance_from_upstream() {
    let origin = Sandbox::new();
    origin.write("a.ts", "1\n");
    origin.commit_all("start");
    origin.git(&["branch", "feature"]);

    let sandbox = Sandbox::new();
    sandbox.git(&["remote", "add", "origin", origin.root.to_str().unwrap()]);
    sandbox.git(&["fetch", "--quiet"]);
    sandbox.git(&[
        "switch",
        "--quiet",
        "--track",
        "--force-create",
        "main",
        "origin/main",
    ]);
    sandbox.write("a.ts", "2\n");
    sandbox.commit_all("ahead");

    let branches = sandbox.repository.branches().unwrap();
    let names: Vec<_> = branches
        .iter()
        .map(|branch| (branch.name.as_str(), branch.place))
        .collect();
    assert_eq!(names[0], ("main", Place::Local));
    assert!(names.contains(&("origin/feature", Place::Remote)));
    assert!(branches[0].is_current);
    assert_eq!(
        (branches[0].tracking.ahead, branches[0].tracking.behind),
        (1, 0)
    );

    let feature = branches
        .iter()
        .find(|branch| branch.name == "origin/feature");
    let feature = feature.unwrap();
    assert_eq!(sandbox.repository.preview_switch(feature).unwrap().len(), 1);
    sandbox.repository.switch(feature).unwrap();
    let head = sandbox.repository.status().unwrap().head;
    assert_eq!(head.branch.as_deref(), Some("feature"));
    assert_eq!(head.upstream.unwrap().name, "origin/feature");
}

#[test]
fn switching_never_overwrites_uncommitted_work() {
    let sandbox = Sandbox::new();
    sandbox.write("a.ts", "1\n");
    sandbox.commit_all("start");
    sandbox.repository.create_branch("other").unwrap();
    sandbox.write("a.ts", "2\n");
    sandbox.commit_all("other");
    sandbox.write("a.ts", "not committed\n");

    let branches = sandbox.repository.branches().unwrap();
    let main = branches
        .iter()
        .find(|branch| branch.name == "main")
        .unwrap();
    assert!(sandbox.repository.switch(main).is_err());
    assert_eq!(sandbox.read("a.ts"), "not committed\n");
    assert!(sandbox.repository.create_branch("--force").is_err());
}

#[test]
fn blames_every_line_and_marks_new_ones() {
    let sandbox = Sandbox::new();
    sandbox.write("a.ts", "one\ntwo\n");
    sandbox.commit_all("start");
    sandbox.write("a.ts", "one\ntwo\n\tthree\n");
    sandbox.commit_all("add three");
    sandbox.write("a.ts", "zero\none\ntwo\n\tthree\n");

    let blame = sandbox.repository.blame(Path::new("a.ts"), None).unwrap();
    let lines: Vec<_> = blame
        .lines
        .iter()
        .map(|line| {
            let commit = &blame.commits[line.commit];
            let subject = if commit.is_uncommitted() {
                "-"
            } else {
                &commit.subject
            };
            (subject, String::from_utf8_lossy(&line.text).into_owned())
        })
        .collect();
    let line = |subject, text: &str| (subject, text.to_owned());
    assert_eq!(
        lines,
        [
            line("-", "zero"),
            line("start", "one"),
            line("start", "two"),
            line("add three", "\tthree"),
        ]
    );
    let old = sandbox.repository.blame(Path::new("a.ts"), Some("HEAD~1"));
    assert_eq!(old.unwrap().lines.len(), 2);
}

#[test]
fn finds_the_git_folder_of_a_linked_worktree() {
    let sandbox = Sandbox::new();
    sandbox.write("a.ts", "1\n");
    sandbox.commit_all("start");
    assert_eq!(sandbox.repository.git_directories().unwrap().len(), 1);

    let linked = sandbox.root.join("linked");
    sandbox.git(&["worktree", "add", "--quiet", linked.to_str().unwrap()]);
    let found = knockon_git::Repository::new(linked)
        .git_directories()
        .unwrap();
    assert_eq!(found.len(), 2);
}
