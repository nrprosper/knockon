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

#[test]
fn finds_files_by_word_and_by_text() {
    let sandbox = Sandbox::new();
    sandbox.write(".gitignore", "dist/\n");
    sandbox.write("a.ts", "user.email;\n");
    sandbox.commit_all("feat: start");
    sandbox.write("b.ts", "emails; '-e'\n");
    sandbox.write("dist/c.ts", "email\n");
    let words = |word: &str| {
        let found = sandbox.repository.files_with_words(&[word.to_owned()]);
        found.unwrap()
    };
    assert_eq!(words("email"), [Path::new("a.ts")]);
    assert!(words("nothing").is_empty());
    let texts = ["-e'".to_owned(), "r.em".to_owned()];
    let found = sandbox.repository.files_with_texts(&texts).unwrap();
    assert_eq!(found, ["a.ts", "b.ts"].map(Path::new));
}
