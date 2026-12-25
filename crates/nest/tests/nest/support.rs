use std::fs;
use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};
use std::process::Command;

use knockon_engine::native::NativeEngine;
use knockon_engine::{Cancel, Version};
use knockon_git::Repository;
use knockon_nest::{Nest, read};
use knockon_protocol::{Location, MissingProvider};

/// A project with a running engine, next to the packages of the sample app.
pub struct Project {
    pub root: PathBuf,
    engine: NativeEngine,
    repository: Repository,
}

fn sample() -> PathBuf {
    let sample = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/nest-sample");
    sample.canonicalize().unwrap()
}

impl Project {
    pub fn sample(name: &str) -> Self {
        let root = fresh(name);
        for part in ["src", "test", "tsconfig.json", "expected.json"] {
            copy(&sample().join(part), &root.join(part));
        }
        Self::start(root)
    }

    pub fn with(name: &str, files: &[(&str, &str)]) -> Self {
        let root = fresh(name);
        let config = r#"{ "compilerOptions": { "experimentalDecorators": true } }"#;
        fs::write(root.join("tsconfig.json"), config).unwrap();
        for (file, text) in files {
            fs::create_dir_all(root.join(file).parent().unwrap()).unwrap();
            fs::write(root.join(file), text).unwrap();
        }
        Self::start(root)
    }

    fn start(root: PathBuf) -> Self {
        symlink(sample().join("node_modules"), root.join("node_modules")).unwrap();
        fs::write(root.join(".gitignore"), "node_modules\n").unwrap();
        let git = Command::new("git")
            .args(["init", "--quiet"])
            .current_dir(&root)
            .status();
        assert!(git.unwrap().success());
        let executable = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/engine/tsc");
        let engine = NativeEngine::start(&executable, &root, &(Box::new(|_, _| {}) as _)).unwrap();
        Self {
            engine,
            repository: Repository::new(root.clone()),
            root,
        }
    }

    pub fn read(&self) -> Nest {
        self.read_version(&Version::default())
    }

    /// The project with other text in one file.
    pub fn read_with(&self, file: &str, old: &str, new: &str) -> Nest {
        let file = self.root.join(file);
        let text = fs::read_to_string(&file).unwrap();
        assert!(text.contains(old), "{} doesn't hold {old}", file.display());
        self.read_version(&Version {
            texts: [(file, text.replacen(old, new, 1))].into(),
            missing: Vec::new(),
        })
    }

    pub fn read_version(&self, version: &Version) -> Nest {
        read(&self.engine, &self.repository, version, &Cancel::default()).unwrap()
    }

    pub fn missing(&self, missing: &[MissingProvider]) -> Vec<String> {
        let mut lines: Vec<_> = missing
            .iter()
            .map(|missing| {
                let MissingProvider {
                    class,
                    needs,
                    module,
                    location,
                } = missing;
                format!("{} {class} needs {needs} in {module}", self.short(location))
            })
            .collect();
        lines.sort();
        lines
    }

    pub fn short(&self, place: &Location) -> String {
        let file = place.file.strip_prefix(&self.root).unwrap();
        format!("{}:{}", file.display(), place.line)
    }
}

/// `GET /users/:id UsersController.findOne [RolesGuard]`
pub fn routes(nest: &Nest) -> Vec<String> {
    let routes = nest.routes.iter().map(|route| {
        let guards: Vec<_> = route
            .guards
            .iter()
            .map(|guard| guard.name.as_str())
            .collect();
        let (method, path, handler) = (&route.method, &route.path, &route.handler);
        format!("{method} {path} {handler} [{}]", guards.join(", "))
    });
    let mut routes: Vec<_> = routes.collect();
    routes.sort();
    routes
}

/// `UsersModule: UsersService = UsersService, exported, for OrdersService`
pub fn providers(nest: &Nest) -> Vec<String> {
    let mut lines = Vec::new();
    for module in &nest.modules {
        for provider in &module.providers {
            let (token, implementation) = (&provider.token, &provider.implementation);
            let mut line = format!("{}: {token} = {implementation}", module.name);
            if provider.is_exported {
                line += ", exported";
            }
            let mut users: Vec<_> = provider
                .used_by
                .iter()
                .map(|user| user.name.as_str())
                .collect();
            users.sort_unstable();
            if !users.is_empty() {
                line += &format!(", for {}", users.join(" and "));
            }
            lines.push(line);
        }
    }
    lines.sort();
    lines
}

fn fresh(name: &str) -> PathBuf {
    let root = Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join("nest")
        .join(name);
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(&root).unwrap();
    root
}

fn copy(from: &Path, to: &Path) {
    if !from.is_dir() {
        fs::copy(from, to).unwrap();
        return;
    }
    fs::create_dir_all(to).unwrap();
    for entry in fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        copy(&entry.path(), &to.join(entry.file_name()));
    }
}
