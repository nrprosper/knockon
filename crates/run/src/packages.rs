use std::fmt;
use std::path::{Path, PathBuf};

use serde::Deserialize;
use serde::de::{IgnoredAny, MapAccess, Visitor};

use crate::Program;

/// A folder with a `package.json`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Package {
    /// Relative to the project. Empty for the project itself.
    pub folder: PathBuf,
    pub name: Option<String>,
    pub scripts: Vec<Script>,
    /// Why the file can't be read.
    pub problem: Option<String>,
    manager: &'static str,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Script {
    pub name: String,
    pub command: String,
}

impl Package {
    pub fn program(&self, root: &Path, script: &Script) -> Program {
        let words = [self.manager, "run", &script.name];
        Program {
            title: script.name.clone(),
            shown: words.join(" "),
            words: words.map(Into::into).to_vec(),
            folder: root.join(&self.folder),
            search: Vec::new(),
            is_shell: false,
        }
    }
}

/// Reads each `package.json` in a list of files. The project's own comes first.
pub fn read_packages(root: &Path, files: &[PathBuf]) -> Vec<Package> {
    let is_manifest = |file: &&PathBuf| file.ends_with("package.json");
    let mut packages: Vec<_> = files
        .iter()
        .filter(is_manifest)
        .filter_map(|file| {
            let folder = file.parent()?.to_owned();
            let text = std::fs::read_to_string(root.join(file)).ok()?;
            let (manifest, problem) = match serde_json::from_str::<Manifest>(&text) {
                Ok(manifest) => (manifest, None),
                Err(error) => (Manifest::default(), Some(error.to_string())),
            };
            Some(Package {
                manager: manager_of(root, &folder),
                name: manifest.name,
                scripts: manifest.scripts.0,
                problem,
                folder,
            })
        })
        .collect();
    packages.sort_by(|one, other| one.folder.cmp(&other.folder));
    packages
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Manifest {
    name: Option<String>,
    pub scripts: Scripts,
    package_manager: Option<String>,
    dependencies: Names,
    dev_dependencies: Names,
}

impl Manifest {
    pub fn read(folder: &Path) -> Option<Self> {
        let text = std::fs::read_to_string(folder.join("package.json")).ok()?;
        serde_json::from_str(&text).ok()
    }

    pub fn uses(&self, package: &str) -> bool {
        let mut all = self.dependencies.0.iter().chain(&self.dev_dependencies.0);
        all.any(|name| name == package)
    }
}

const LOCK_FILES: [(&str, &str); 6] = [
    ("pnpm-lock.yaml", "pnpm"),
    ("yarn.lock", "yarn"),
    ("bun.lock", "bun"),
    ("bun.lockb", "bun"),
    ("package-lock.json", "npm"),
    ("npm-shrinkwrap.json", "npm"),
];

/// The closest folder that says so decides, up to the project itself.
fn manager_of(root: &Path, folder: &Path) -> &'static str {
    for folder in folder.ancestors() {
        let folder = root.join(folder);
        let wanted = Manifest::read(&folder).and_then(|manifest| manifest.package_manager);
        let wanted = wanted.as_deref().and_then(|name| name.split('@').next());
        let known = ["pnpm", "yarn", "bun", "npm"].into_iter();
        if let Some(manager) = known.into_iter().find(|name| Some(*name) == wanted) {
            return manager;
        }
        let mut locks = LOCK_FILES.iter();
        if let Some((_, manager)) = locks.find(|(file, _)| folder.join(file).is_file()) {
            return manager;
        }
    }
    "npm"
}

/// Scripts in the order that people wrote them.
#[derive(Debug, Default)]
pub struct Scripts(pub Vec<Script>);

#[derive(Debug, Default)]
struct Names(Vec<String>);

impl<'de> Deserialize<'de> for Scripts {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct InOrder;
        impl<'de> Visitor<'de> for InOrder {
            type Value = Scripts;
            fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                formatter.write_str("scripts with their commands")
            }
            fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Scripts, A::Error> {
                let mut scripts = Vec::new();
                while let Some((name, command)) = map.next_entry()? {
                    scripts.push(Script { name, command });
                }
                Ok(Scripts(scripts))
            }
        }
        deserializer.deserialize_map(InOrder)
    }
}

impl<'de> Deserialize<'de> for Names {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct Keys;
        impl<'de> Visitor<'de> for Keys {
            type Value = Names;
            fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                formatter.write_str("packages with their versions")
            }
            fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Names, A::Error> {
                let mut names = Vec::new();
                while let Some((name, IgnoredAny)) = map.next_entry()? {
                    names.push(name);
                }
                Ok(Names(names))
            }
        }
        deserializer.deserialize_map(Keys)
    }
}
