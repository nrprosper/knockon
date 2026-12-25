use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::thread;
use std::time::{Duration, UNIX_EPOCH};

use knockon_git::{Conflicts, Copy};

use crate::support::Sandbox;

fn project() -> Sandbox {
    let sandbox = Sandbox::new();
    sandbox.write(".gitignore", "node_modules/\n");
    sandbox.write("package.json", "{}\n");
    sandbox.write("a.ts", "1\n2\n3\n");
    sandbox.write("old.ts", "old\n");
    sandbox.commit_all("first");
    sandbox.write("node_modules/pkg/index.js", "installed\n");
    sandbox
}

#[test]
fn work_in_a_copy_reaches_the_project_only_as_a_patch() {
    let sandbox = project();
    // Edits of the user, which the copy starts from.
    sandbox.write("mine.ts", "mine\n");
    sandbox.write("package.json", "{\"edited\": true}\n");
    let before = sandbox.git(&["status", "--porcelain"]);
    let folder = sandbox
        .root
        .join("../copy-of-")
        .with_extension(std::process::id().to_string());
    let mut copy = sandbox.repository.copy_to(&folder).unwrap();
    assert_eq!(copy.patch().unwrap(), b"");
    assert!(copy.root().join("node_modules/pkg/index.js").exists());
    assert_eq!(
        fs::read_to_string(copy.root().join("mine.ts")).unwrap(),
        "mine\n"
    );

    fs::write(copy.root().join("a.ts"), "1\ntwo\n3\n").unwrap();
    fs::write(copy.root().join("new.ts"), "new\n").unwrap();
    fs::remove_file(copy.root().join("old.ts")).unwrap();
    let in_copy = |arguments: &[&str]| {
        let folder = copy.root().to_str().unwrap();
        sandbox.git(&[&["-C", folder], arguments].concat())
    };
    in_copy(&["add", "new.ts"]);
    in_copy(&["commit", "--quiet", "--message", "agents commit too"]);
    let patch = copy.patch().unwrap();
    let text = String::from_utf8(patch.clone()).unwrap();
    assert!(text.contains("+two") && text.contains("b/new.ts") && text.contains("-old"));
    assert!(
        !text.contains("node_modules") && !text.contains("mine"),
        "{text}"
    );
    assert_eq!(sandbox.git(&["status", "--porcelain"]), before);

    copy.gather().unwrap();
    assert!(in_copy(&["status", "--porcelain"]).contains("new.ts"));
    assert_eq!(copy.patch().unwrap(), patch);

    sandbox.repository.take_over(&patch).unwrap();
    assert_eq!(
        fs::read_to_string(sandbox.root.join("a.ts")).unwrap(),
        "1\ntwo\n3\n"
    );
    assert!(!sandbox.root.join("old.ts").exists());
    sandbox.repository.take_back(&patch).unwrap();
    assert_eq!(sandbox.git(&["status", "--porcelain"]), before);

    // Taken over, so it isn't a difference any more, until that is undone.
    sandbox.repository.take_over(&patch).unwrap();
    assert_eq!(copy.catch_up(Conflicts::Refuse).unwrap(), none());
    assert_eq!(copy.patch().unwrap(), b"");
    sandbox.repository.take_back(&patch).unwrap();
    copy.start_from_project().unwrap();
    assert_eq!(copy.patch().unwrap(), patch);

    copy.delete().unwrap();
    assert!(!folder.exists());
    assert!(sandbox.root.join("node_modules/pkg/index.js").exists());
    assert_eq!(sandbox.git(&["worktree", "list"]).lines().count(), 1);
}

#[test]
fn a_patch_that_does_not_fit_changes_nothing() {
    let sandbox = project();
    let folder = sandbox
        .root
        .join("../copy-two-")
        .with_extension(std::process::id().to_string());
    let copy = sandbox.repository.copy_to(&folder).unwrap();
    fs::write(copy.root().join("a.ts"), "1\ntwo\n3\n").unwrap();
    fs::write(copy.root().join("new.ts"), "new\n").unwrap();
    let patch = copy.patch().unwrap();
    copy.delete().unwrap();

    sandbox.write("a.ts", "1\nZWEI\n3\n");
    assert!(sandbox.repository.take_over(&patch).is_err());
    assert!(!sandbox.root.join("new.ts").exists());

    sandbox.write("a.ts", "1\n2\n3\n");
    sandbox.repository.take_over(&patch).unwrap();
    sandbox.write("a.ts", "1\nthree\n3\n");
    assert!(sandbox.repository.take_back(&patch).is_err());
    assert!(sandbox.root.join("new.ts").exists());
}

#[test]
fn a_copy_takes_over_what_changed_in_the_project() {
    let sandbox = project();
    let folder = sandbox.root.with_extension("behind");
    let mut copy = sandbox.repository.copy_to(&folder).unwrap();
    let read = |file: &str| fs::read_to_string(folder.join(file));
    fs::write(folder.join("a.ts"), "1\n2\n3\nwork\n").unwrap();
    fs::write(folder.join("work.ts"), "work\n").unwrap();
    let work = |copy: &Copy| {
        let patch = String::from_utf8(copy.patch().unwrap()).unwrap();
        let lines = patch.lines().filter(|line| line.starts_with(['+', '-']));
        lines.map(str::to_owned).collect::<Vec<_>>()
    };
    let before = work(&copy);

    // Committed, staged, new and deleted: everything counts.
    sandbox.write("package.json", "{\"new\": 1}\n");
    sandbox.commit_all("second");
    sandbox.write("a.ts", "project\n2\n3\n");
    sandbox.git(&["add", "a.ts"]);
    sandbox.write("new.ts", "new\n");
    fs::remove_file(sandbox.root.join("old.ts")).unwrap();
    let status = sandbox.git(&["status", "--porcelain"]);

    assert_eq!(copy.catch_up(Conflicts::Refuse).unwrap(), none());
    assert_eq!(read("a.ts").unwrap(), "project\n2\n3\nwork\n");
    assert_eq!(read("package.json").unwrap(), "{\"new\": 1}\n");
    assert_eq!(read("new.ts").unwrap(), "new\n");
    assert!(read("old.ts").is_err());
    assert!(read("node_modules/pkg/index.js").is_ok());
    assert_eq!(work(&copy), before);
    assert_eq!(sandbox.git(&["status", "--porcelain"]), status);
    copy.delete().unwrap();
}

#[test]
fn two_changes_of_one_line_are_never_mixed_silently() {
    let sandbox = project();
    let folder = sandbox.root.with_extension("clash");
    let mut copy = sandbox.repository.copy_to(&folder).unwrap();
    let read = |file: &str| fs::read_to_string(folder.join(file)).unwrap();
    fs::write(folder.join("a.ts"), "1\nwork\n3\n").unwrap();
    sandbox.write("a.ts", "1\nproject\n3\n");
    sandbox.write("new.ts", "new\n");
    let patch = copy.patch().unwrap();

    let clashes = [PathBuf::from("a.ts")];
    assert_eq!(copy.catch_up(Conflicts::Refuse).unwrap(), clashes);
    assert_eq!(read("a.ts"), "1\nwork\n3\n");
    assert!(!folder.join("new.ts").exists());
    assert_eq!(copy.patch().unwrap(), patch);

    assert_eq!(copy.catch_up(Conflicts::Mark).unwrap(), clashes);
    let marked = read("a.ts");
    for line in ["<<<<<<<", "project", "=======", "work", ">>>>>>>"] {
        assert!(marked.contains(line), "{line} is not in {marked}");
    }
    assert_eq!(read("new.ts"), "new\n");

    // Whoever cleans that up has work that fits again.
    fs::write(folder.join("a.ts"), "1\nboth\n3\n").unwrap();
    sandbox
        .repository
        .take_over(&copy.patch().unwrap())
        .unwrap();
    let merged = fs::read_to_string(sandbox.root.join("a.ts")).unwrap();
    assert_eq!(merged, "1\nboth\n3\n");
    copy.delete().unwrap();
}

fn none() -> Vec<PathBuf> {
    Vec::new()
}

#[test]
fn making_a_copy_runs_no_hook() {
    let sandbox = project();
    let hook = sandbox.root.join(".git/hooks/post-checkout");
    fs::create_dir_all(hook.parent().unwrap()).unwrap();
    fs::write(&hook, "#!/bin/sh\ntouch \"$GIT_DIR/ran\" ran\n").unwrap();
    fs::set_permissions(&hook, fs::Permissions::from_mode(0o755)).unwrap();
    let folder = sandbox
        .root
        .join("../copy-hook")
        .with_extension(std::process::id().to_string());
    let copy = sandbox.repository.copy_to(&folder).unwrap();
    assert!(!copy.root().join("ran").exists());
    copy.delete().unwrap();
}

#[test]
fn a_whole_patch_leaves_the_index_alone() {
    let sandbox = project();
    sandbox.write("a.ts", "1\nstaged\n3\n");
    sandbox.git(&["add", "a.ts"]);
    sandbox.write("a.ts", "1\nlater\n3\n");
    sandbox.write("new.ts", "new\n");
    let before = sandbox.git(&["status", "--porcelain"]);
    let patch = String::from_utf8(sandbox.repository.whole_patch().unwrap()).unwrap();
    assert!(patch.contains("+later") && patch.contains("+new"));
    assert!(!patch.contains("staged") && !patch.contains("installed"));
    assert_eq!(sandbox.git(&["status", "--porcelain"]), before);
    assert_eq!(sandbox.staged("a.ts"), "1\nstaged\n3\n");
}

#[test]
fn an_edit_right_after_staging_is_in_the_patch() {
    let sandbox = project();
    let into_second = || UNIX_EPOCH.elapsed().unwrap().subsec_millis();
    // Git compares whole seconds, so both versions have to be written in the same one.
    thread::sleep(Duration::from_millis(u64::from(1010 - into_second())));
    sandbox.write("a.ts", "staged\n");
    sandbox.git(&["add", "a.ts"]);
    sandbox.write("a.ts", "edited\n");
    thread::sleep(Duration::from_secs(1));
    let patch = String::from_utf8(sandbox.repository.whole_patch().unwrap()).unwrap();
    assert!(patch.contains("+edited"), "{patch}");
}
