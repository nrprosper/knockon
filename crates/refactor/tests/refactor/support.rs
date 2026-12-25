use std::collections::BTreeMap;
use std::fs;
use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};
use std::process::Command;

use knockon_engine::native::NativeEngine;
use knockon_engine::{Cancel, CodeEngine, Position, is_skipped};
use knockon_git::Repository;
use knockon_protocol::NewParameter;
use knockon_refactor::{
    History, Plan, Project, RefactorError, change_signature, move_file, rename, signature,
};

/// A project on disk with a running engine.
pub struct Sample {
    pub root: PathBuf,
    engine: NativeEngine,
    repository: Repository,
    cancel: Cancel,
    pub history: History,
}

impl Sample {
    pub fn nest(name: &str) -> Self {
        let sample = nest_sample();
        let root = fresh(name);
        copy(&sample, &root);
        // It names every file, and it isn't part of the app.
        fs::remove_file(root.join("expected.json")).unwrap();
        symlink(sample.join("node_modules"), root.join("node_modules")).unwrap();
        Self::start(root)
    }

    pub fn with(name: &str, files: &[(&str, &str)]) -> Self {
        let root = fresh(name);
        put(
            &root,
            "tsconfig.json",
            r#"{ "compilerOptions": { "strict": true, "types": [] } }"#,
        );
        for (file, text) in files {
            put(&root, file, text);
        }
        Self::start(root)
    }

    fn start(root: PathBuf) -> Self {
        let done = Command::new("git")
            .args(["init", "--quiet", "--initial-branch=main"])
            .current_dir(&root)
            .status();
        assert!(done.unwrap().success());
        put(&root, ".gitignore", "node_modules\n");
        let executable = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/engine/tsc");
        let engine = NativeEngine::start(&executable, &root, &(Box::new(|_, _| {}) as _)).unwrap();
        Self {
            engine,
            repository: Repository::new(root.clone()),
            cancel: Cancel::default(),
            history: History::new(root.with_extension("history")),
            root,
        }
    }

    fn project(&self) -> Project<'_> {
        Project {
            engine: &self.engine,
            repository: &self.repository,
            cancel: &self.cancel,
        }
    }

    /// Finds the first `|` of a text such as `user.|email` in a file.
    pub fn at(&self, file: &str, mark: &str) -> Position {
        let before = mark.find('|').unwrap();
        let file = self.root.join(file);
        let text = fs::read_to_string(&file).unwrap();
        let found = text.find(&mark.replace('|', "")).expect(mark) + before;
        let start = text[..found].rfind('\n').map_or(0, |at| at + 1);
        Position {
            file,
            line: u32::try_from(text[..found].matches('\n').count() + 1).unwrap(),
            column: u32::try_from(text[start..found].encode_utf16().count() + 1).unwrap(),
        }
    }

    pub fn rename(&self, file: &str, mark: &str, new: &str) -> Result<Plan, RefactorError> {
        rename(self.project(), &self.at(file, mark), new)
    }

    pub fn move_file(&self, from: &str, to: &str) -> Result<Plan, RefactorError> {
        move_file(self.project(), Path::new(from), Path::new(to))
    }

    pub fn parameters(&self, file: &str, mark: &str) -> Result<Vec<String>, RefactorError> {
        Ok(signature(self.project(), &self.at(file, mark))?.parameters)
    }

    pub fn change(
        &self,
        file: &str,
        mark: &str,
        new: &[NewParameter],
    ) -> Result<Plan, RefactorError> {
        change_signature(self.project(), &self.at(file, mark), new)
    }

    /// Writes a plan, and tells the engine about it.
    pub fn apply(&self, plan: &Plan) -> Result<(), RefactorError> {
        self.history.apply(plan, &self.root)?;
        self.engine.files_changed(&plan.changed_files()).unwrap();
        Ok(())
    }

    /// Errors that the code would have after a plan.
    pub fn errors(&self, plan: &Plan) -> Vec<String> {
        let files = plan.to_check();
        let found = self
            .engine
            .problems_in(&plan.version(), &files, &self.cancel);
        let found = found.unwrap().into_iter().map(|problem| {
            let file = problem.start.file.strip_prefix(&self.root).unwrap();
            format!(
                "{}:{} {}",
                file.display(),
                problem.start.line,
                problem.message
            )
        });
        found.collect()
    }

    /// Every file of the project with its text.
    pub fn files(&self) -> BTreeMap<String, String> {
        let mut files = BTreeMap::new();
        read(&self.root, &self.root, &mut files);
        files
    }

    pub fn write(&self, file: &str, text: &str) {
        put(&self.root, file, text);
    }

    pub fn read(&self, file: &str) -> String {
        fs::read_to_string(self.root.join(file)).unwrap()
    }
}

/// The lines that a plan writes, by their old number.
pub fn new_lines(sample: &Sample, plan: &Plan) -> BTreeMap<String, String> {
    let mut lines = BTreeMap::new();
    for change in &plan.files {
        let file = change.path.strip_prefix(&sample.root).unwrap();
        let (old, new) = (change.old.lines(), change.new.lines());
        assert_eq!(
            old.clone().count(),
            new.clone().count(),
            "{}",
            file.display()
        );
        for (number, (_, new)) in (1..).zip(old.zip(new)).filter(|(_, (old, new))| old != new) {
            lines.insert(
                format!("{}:{number}", file.display()),
                new.trim().to_owned(),
            );
        }
    }
    lines
}

pub fn text_of<'a>(plan: &'a Plan, file: &str) -> &'a str {
    let mut files = plan.files.iter();
    let change = files.find(|change| change.path.ends_with(file));
    &change.expect(file).new
}

pub fn notes(plan: &Plan) -> Vec<String> {
    let notes = plan.notes.iter().map(|note| {
        let file = note.location.file.file_name().unwrap().to_string_lossy();
        format!("{file}:{} {}", note.location.line, note.text)
    });
    notes.collect()
}

pub fn refusal(result: Result<Plan, RefactorError>) -> String {
    match result {
        Err(RefactorError::Refused(reason)) => reason,
        other => panic!("{other:?}"),
    }
}

pub fn keep(from: u32, text: &str) -> NewParameter {
    NewParameter {
        from: Some(from),
        text: text.to_owned(),
        argument: None,
    }
}

pub fn add(text: &str, argument: &str) -> NewParameter {
    NewParameter {
        from: None,
        text: text.to_owned(),
        argument: Some(argument.to_owned()),
    }
}

pub fn nest_sample() -> PathBuf {
    let sample = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/nest-sample");
    sample.canonicalize().unwrap()
}

fn fresh(name: &str) -> PathBuf {
    let root = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
    let _ = fs::remove_dir_all(&root);
    let _ = fs::remove_file(root.with_extension("history"));
    fs::create_dir_all(&root).unwrap();
    root
}

fn put(root: &Path, file: &str, text: &str) {
    let file = root.join(file);
    fs::create_dir_all(file.parent().unwrap()).unwrap();
    fs::write(file, text).unwrap();
}

fn copy(from: &Path, to: &Path) {
    fs::create_dir_all(to).unwrap();
    for entry in fs::read_dir(from).unwrap().map(Result::unwrap) {
        let target = to.join(entry.file_name());
        if entry.file_type().unwrap().is_file() {
            fs::copy(entry.path(), target).unwrap();
        } else if !is_skipped(&entry.file_name().to_string_lossy()) {
            copy(&entry.path(), &target);
        }
    }
}

fn read(root: &Path, folder: &Path, files: &mut BTreeMap<String, String>) {
    for entry in fs::read_dir(folder).unwrap().map(Result::unwrap) {
        let path = entry.path();
        if entry.file_type().unwrap().is_file() {
            let name = path.strip_prefix(root).unwrap().display().to_string();
            files.insert(name, fs::read_to_string(&path).unwrap());
        } else if !is_skipped(&entry.file_name().to_string_lossy()) {
            // An empty folder counts too.
            files.insert(
                path.strip_prefix(root).unwrap().display().to_string(),
                String::new(),
            );
            read(root, &path, files);
        }
    }
}
