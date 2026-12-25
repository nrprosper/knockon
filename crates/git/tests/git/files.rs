use std::path::Path;

use crate::support::Sandbox;

#[test]
fn lists_new_files_and_leaves_out_ignored_ones() {
    let sandbox = Sandbox::new();
    sandbox.write(".gitignore", "dist/\n");
    sandbox.write("src/kept.ts", "");
    sandbox.write("src/with space é.ts", "");
    sandbox.commit_all("feat: start");
    sandbox.write("src/new.ts", "");
    sandbox.write("dist/built.js", "");

    let mut files = sandbox.repository.files().unwrap();
    files.sort();
    let expected = [
        ".gitignore",
        "src/kept.ts",
        "src/new.ts",
        "src/with space é.ts",
    ];
    assert_eq!(files, expected.map(Path::new));
}

#[test]
fn a_conflicted_file_is_listed_once() {
    let sandbox = Sandbox::new();
    sandbox.write("a.ts", "start\n");
    sandbox.commit_all("feat: start");
    sandbox.git(&["switch", "--quiet", "--create", "other"]);
    sandbox.write("a.ts", "theirs\n");
    sandbox.commit_all("feat: theirs");
    sandbox.git(&["switch", "--quiet", "-"]);
    sandbox.write("a.ts", "ours\n");
    sandbox.commit_all("feat: ours");
    let merge = std::process::Command::new("git")
        .arg("-C")
        .arg(&sandbox.root)
        .args(["merge", "--quiet", "other"])
        .output();
    assert!(!merge.unwrap().status.success());
    assert_eq!(sandbox.repository.files().unwrap(), [Path::new("a.ts")]);
}
