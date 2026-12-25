use std::cell::RefCell;
use std::fs;
use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};
use std::process::Command;

use knockon_engine::native::NativeEngine;
use knockon_engine::{Cancel, ChangeKind, CodeEngine, FileChange, is_skipped};
use knockon_git::Repository;
use knockon_impact::{ImpactError, Planned, analyse, check_plan};
use knockon_protocol::{EditKind, ImpactPage, ImpactScope, Location};

/// A committed project with a running engine.
pub struct Project {
    pub root: PathBuf,
    engine: NativeEngine,
    repository: Repository,
}

impl Project {
    pub fn sample(name: &str) -> Self {
        let sample = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/nest-sample");
        let sample = sample.canonicalize().unwrap();
        let root = fresh(name);
        copy(&sample, &root);
        symlink(sample.join("node_modules"), root.join("node_modules")).unwrap();
        fs::write(root.join(".gitignore"), "node_modules\n").unwrap();
        Self::start(root)
    }

    pub fn with(name: &str, files: &[(&str, &str)]) -> Self {
        let root = fresh(name);
        fs::write(root.join("tsconfig.json"), "{}").unwrap();
        for (file, text) in files {
            put(&root, file, text);
        }
        Self::start(root)
    }

    fn start(root: PathBuf) -> Self {
        git(&root, &["init", "--quiet", "--initial-branch=main"]);
        let executable = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/engine/tsc");
        let engine = NativeEngine::start(&executable, &root, &(Box::new(|_, _| {}) as _)).unwrap();
        let project = Self {
            engine,
            repository: Repository::new(root.clone()),
            root,
        };
        project.commit();
        project
    }

    pub fn git(&self, arguments: &[&str]) {
        git(&self.root, arguments);
    }

    pub fn commit(&self) {
        self.git(&["add", "--all"]);
        self.git(&["commit", "--quiet", "--message", "chore: save"]);
    }

    pub fn write(&self, file: &str, text: &str) {
        let kind = match self.root.join(file).exists() {
            true => ChangeKind::Changed,
            false => ChangeKind::Created,
        };
        put(&self.root, file, text);
        self.tell(file, kind);
    }

    pub fn replace(&self, file: &str, old: &str, new: &str) {
        let text = fs::read_to_string(self.root.join(file)).unwrap();
        assert!(text.contains(old), "{file} doesn't hold {old}");
        self.write(file, &text.replacen(old, new, 1));
    }

    /// Tells the engine about a file that Git wrote.
    pub fn changed(&self, file: &str) {
        self.tell(file, ChangeKind::Changed);
    }

    pub fn delete(&self, file: &str) {
        fs::remove_file(self.root.join(file)).unwrap();
        self.tell(file, ChangeKind::Deleted);
    }

    fn tell(&self, file: &str, kind: ChangeKind) {
        let file = self.root.join(file);
        self.engine
            .files_changed(&[FileChange { file, kind }])
            .unwrap();
    }

    pub fn impact(&self) -> Impact {
        self.impact_of(ImpactScope::Uncommitted)
    }

    /// What edits would break that aren't on disk.
    pub fn check(&self, plan: &Planned) -> Impact {
        let pages = RefCell::new(Vec::new());
        let respond = |page| pages.borrow_mut().push(page);
        let cancel = Cancel::default();
        check_plan(&self.engine, &self.repository, plan, &cancel, &respond).unwrap();
        Impact::new(&self.root, pages.into_inner())
    }

    /// Cancels as soon as the first page arrives.
    pub fn cancelled_impact(&self) -> (Result<(), ImpactError>, Vec<ImpactPage>) {
        let (cancel, pages) = (Cancel::default(), RefCell::new(Vec::new()));
        let respond = |page| {
            pages.borrow_mut().push(page);
            cancel.cancel();
        };
        let scope = ImpactScope::Uncommitted;
        let result = analyse(&self.engine, &self.repository, scope, &cancel, &respond);
        (result, pages.into_inner())
    }

    pub fn impact_of(&self, scope: ImpactScope) -> Impact {
        let pages = RefCell::new(Vec::new());
        let respond = |page| pages.borrow_mut().push(page);
        analyse(
            &self.engine,
            &self.repository,
            scope,
            &Cancel::default(),
            &respond,
        )
        .unwrap();
        Impact::new(&self.root, pages.into_inner())
    }
}

/// Everything that was found, in words and in a fixed order.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Impact {
    pub touches: Vec<String>,
    pub used_at: Vec<String>,
    pub tests: Vec<String>,
    pub routes: Vec<String>,
    pub missing: Vec<String>,
    pub lost_routes: Vec<String>,
    pub breaks: Vec<String>,
    /// Errors with the names of the changes that caused them.
    pub causes: Vec<String>,
    pub base: String,
    pub is_partial: bool,
    pub unseen: Vec<String>,
    /// Changed symbols and checked files.
    pub steps: u32,
}

impl Impact {
    fn new(root: &Path, pages: Vec<ImpactPage>) -> Self {
        let last = pages.last().unwrap();
        assert!(last.last && last.done == last.total, "{last:?}");
        assert_eq!(pages.iter().filter(|page| page.last).count(), 1);
        let mut impact = Self {
            base: pages[0].base.clone(),
            is_partial: last.is_partial,
            unseen: last.unseen_packages.clone(),
            steps: last.total,
            ..Self::default()
        };
        let mut names = Vec::new();
        for page in pages {
            for change in page.changes {
                let container = change.container.map(|name| name + ".").unwrap_or_default();
                names.push(format!("{container}{}", change.name));
                let edit = match change.edit {
                    EditKind::Added => "added",
                    EditKind::Changed => "changed",
                    EditKind::Removed => "removed",
                };
                let name = &names[change.id as usize];
                impact.touches.push(format!("{edit} {name}"));
            }
            let usages = page.usages.iter();
            impact
                .used_at
                .extend(usages.map(|usage| short(root, &usage.location)));
            impact
                .tests
                .extend(page.tests.into_iter().map(|test| test.name));
            let routes = page.routes.iter();
            impact
                .routes
                .extend(routes.map(|route| format!("{} {}", route.method, route.path)));
            for missing in page.missing {
                let place = short(root, &missing.location);
                let (class, needs, module) = (missing.class, missing.needs, missing.module);
                let line = format!("{place} {class} needs {needs} in {module}");
                impact.missing.push(line);
            }
            for lost in page.lost_routes {
                let guards = lost.guards.join(", ");
                let line = format!("{} {} [{guards}]", lost.method, lost.path);
                impact.lost_routes.push(line);
            }
            for found in page.problems {
                let place = short(root, &found.problem.start);
                let causes = found.changes.iter().map(|id| names[*id as usize].as_str());
                let causes = causes.collect::<Vec<_>>().join(", ");
                impact.causes.push(format!("{place} {causes}"));
                impact.breaks.push(place);
            }
        }
        for list in [
            &mut impact.touches,
            &mut impact.used_at,
            &mut impact.tests,
            &mut impact.routes,
            &mut impact.missing,
            &mut impact.lost_routes,
            &mut impact.breaks,
            &mut impact.causes,
        ] {
            list.sort();
            list.dedup();
        }
        impact
    }
}

fn short(root: &Path, place: &Location) -> String {
    let file = place.file.strip_prefix(root).unwrap();
    format!("{}:{}", file.display(), place.line)
}

fn fresh(name: &str) -> PathBuf {
    let root = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("impact-{name}"));
    let _ = fs::remove_dir_all(&root);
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

fn git(root: &Path, arguments: &[&str]) {
    let identity = [
        "user.name=Ada",
        "user.email=ada@example.com",
        "commit.gpgSign=false",
    ];
    let mut command = Command::new("git");
    command.arg("-C").arg(root);
    for setting in identity {
        command.args(["-c", setting]);
    }
    assert!(command.args(arguments).status().unwrap().success());
}
