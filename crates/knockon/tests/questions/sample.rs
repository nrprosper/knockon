use std::fs;
use std::io::{Read, Write};
use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::thread;

use knockon_protocol::Endpoint;
use serde_json::Value;

use crate::shared;

/// The sample app as a committed project with a daemon of its own.
pub struct Sample {
    pub folder: PathBuf,
    pub root: PathBuf,
}

#[derive(Debug)]
pub struct Said {
    pub code: Option<i32>,
    pub output: String,
    pub errors: String,
}

impl Sample {
    pub fn new(name: &str) -> Self {
        let folder = shared::new_folder(name);
        let root = folder.join("project");
        let sample = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/nest-sample");
        let sample = sample.canonicalize().unwrap();
        copy(&sample, &root);
        symlink(sample.join("node_modules"), root.join("node_modules")).unwrap();
        fs::write(root.join(".gitignore"), "node_modules\n").unwrap();
        fs::create_dir_all(folder.join("runtime")).unwrap();
        let sample = Self { folder, root };
        sample.git(&["init", "--quiet", "--initial-branch=main"]);
        sample.commit();
        sample
    }

    pub fn git(&self, arguments: &[&str]) -> String {
        let git = self.git_command(arguments).output().unwrap();
        assert!(git.status.success(), "{git:?}");
        String::from_utf8(git.stdout).unwrap()
    }

    /// Git with the surroundings that a hook needs to find the right daemon.
    pub fn git_command(&self, arguments: &[&str]) -> Command {
        let mut git = Command::new("git");
        for (name, value) in shared::knockon(&self.folder).get_envs() {
            git.env(name, value.unwrap());
        }
        git.arg("-C")
            .arg(&self.root)
            .args(["-c", "user.name=Test", "-c", "user.email=test@example.com"])
            .args(["-c", "commit.gpgsign=false"])
            .args(arguments);
        git
    }

    pub fn commit(&self) {
        self.git(&["add", "--all"]);
        self.git(&["commit", "--quiet", "--message", "chore: save"]);
    }

    pub fn assert_untouched(&self) {
        assert_eq!(self.git(&["status", "--porcelain"]), "");
    }

    pub fn replace(&self, file: &str, old: &str, new: &str) {
        let file = self.root.join(file);
        let text = fs::read_to_string(&file).unwrap();
        assert!(text.contains(old), "{} doesn't hold {old}", file.display());
        fs::write(file, text.replacen(old, new, 1)).unwrap();
    }

    /// The code of a line such as `src/main.ts:5`.
    pub fn line(&self, place: &str) -> String {
        let (file, line) = place.rsplit_once(':').unwrap();
        let text = fs::read_to_string(self.root.join(file)).unwrap();
        let line = text.lines().nth(line.parse::<usize>().unwrap() - 1);
        line.unwrap().trim().to_owned()
    }

    pub fn ask(&self, words: &[&str]) -> Said {
        let run = shared::knockon(&self.folder)
            .args(words)
            .current_dir(&self.root)
            .stdin(Stdio::null())
            .output()
            .unwrap();
        Said {
            code: run.status.code(),
            output: String::from_utf8(run.stdout).unwrap(),
            errors: String::from_utf8(run.stderr).unwrap(),
        }
    }

    pub fn json(&self, words: &[&str]) -> Value {
        let said = self.ask(&[words, &["--json"]].concat());
        serde_json::from_str(&said.output).unwrap_or_else(|_| panic!("{words:?}: {said:?}"))
    }

    pub fn has_daemon(&self, root: &Path) -> bool {
        Endpoint::new(&self.folder.join("runtime"), root)
            .socket
            .exists()
    }

    /// Asks in a terminal, where somebody types an answer.
    pub fn ask_and_type(&self, words: &[&str], typed: &str) -> Said {
        let (mut controller, terminal) = shared::open_terminal();
        let mut child = shared::knockon(&self.folder)
            .args(words)
            .current_dir(&self.root)
            .stdin(Stdio::from(terminal.try_clone().unwrap()))
            .stdout(Stdio::from(terminal.try_clone().unwrap()))
            .stderr(Stdio::from(terminal))
            .spawn()
            .unwrap();
        controller.write_all(typed.as_bytes()).unwrap();
        let reader = thread::spawn(move || {
            let mut output = Vec::new();
            // The end of a terminal is an error, which comes after all the text.
            let _ = controller.read_to_end(&mut output);
            String::from_utf8_lossy(&output).into_owned()
        });
        let code = child.wait().unwrap().code();
        Said {
            code,
            output: reader.join().unwrap(),
            errors: String::new(),
        }
    }
}

impl Drop for Sample {
    fn drop(&mut self) {
        shared::stop_daemon(&self.folder);
        if !thread::panicking() {
            fs::remove_dir_all(&self.folder).unwrap();
        }
    }
}

/// What somebody wrote down by hand about the sample app.
pub fn labels(kind: &str) -> Vec<Value> {
    let file = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/nest-sample");
    let text = fs::read_to_string(file.join("expected.json")).unwrap();
    let labels: Value = serde_json::from_str(&text).unwrap();
    labels[kind].as_array().unwrap().clone()
}

pub fn text<'a>(value: &'a Value, key: &str) -> &'a str {
    value[key].as_str().unwrap()
}

pub fn texts(value: &Value) -> Vec<&str> {
    let items = value.as_array().unwrap().iter();
    items.map(|item| item.as_str().unwrap()).collect()
}

/// Places of an answer as `file:line`, each one once.
pub fn places(value: &Value) -> Vec<String> {
    let items = value.as_array().unwrap().iter();
    let mut places: Vec<_> = items
        .map(|place| format!("{}:{}", text(place, "file"), place["line"]))
        .collect();
    places.sort();
    places.dedup();
    places
}

fn copy(from: &Path, to: &Path) {
    fs::create_dir_all(to).unwrap();
    for entry in fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        let (path, target) = (entry.path(), to.join(entry.file_name()));
        if entry.file_name() == "node_modules" {
            continue;
        }
        if path.is_dir() {
            copy(&path, &target);
        } else {
            fs::copy(&path, &target).unwrap();
        }
    }
}
