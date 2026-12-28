use std::collections::HashSet;
use std::path::{Path, PathBuf};

use serde_json::{Map, Value, json};

const FIRST_VERSION_WITH_NEW_DEFAULTS: u32 = 6;

/// Which files an adjusted config should load.
pub enum Files<'a> {
    Unchanged,
    Only(&'a [PathBuf]),
    /// The parent's list was shortened, and this config must not inherit that.
    NotInherited,
}

/// One config file and everything it extends, nearest first.
pub struct ConfigChain {
    links: Vec<(PathBuf, Value)>,
}

impl ConfigChain {
    pub fn read(file: &Path, read: &impl Fn(&Path) -> Option<Value>) -> Option<Self> {
        let mut links = vec![(file.to_owned(), read(file)?)];
        let mut seen = HashSet::from([file.to_owned()]);
        let mut next = 0;
        while let Some((file, config)) = links.get(next) {
            let parents: Vec<_> = extended_by(config)
                .into_iter()
                .filter_map(|name| resolve(file, name))
                .collect();
            for parent in parents.into_iter().rev() {
                if seen.insert(parent.clone())
                    && let Some(config) = read(&parent)
                {
                    links.push((parent, config));
                }
            }
            next += 1;
        }
        Some(Self { links })
    }

    pub fn parents(&self) -> impl Iterator<Item = &Path> {
        self.links.iter().skip(1).map(|(file, _)| file.as_path())
    }

    pub fn names_files(&self) -> bool {
        self.links
            .iter()
            .any(|(_, config)| config.get("files").is_some())
    }

    /// True when TypeScript would give this config every file below its folder.
    pub fn takes_everything(&self) -> bool {
        self.links
            .iter()
            .all(|(_, config)| config.get("files").is_none() && config.get("include").is_none())
    }

    /// The configs of the projects that this one points to.
    pub fn references(&self) -> Vec<PathBuf> {
        let (file, config) = &self.links[0];
        let directory = file.parent().unwrap_or(file);
        config["references"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|reference| reference["path"].as_str())
            .map(|path| normalize(&directory.join(path)))
            .filter_map(|path| config_at(&path))
            .collect()
    }

    /// Rewrites the config for TypeScript 7, or returns `None` when it needs no change.
    ///
    /// Version 7 rejects `baseUrl`, and version 6 changed defaults that 5.x projects rely on.
    pub fn adjusted(&self, project_version: Option<u32>, files: &Files<'_>) -> Option<Value> {
        let base_url = self
            .option("baseUrl")
            .and_then(|(file, value)| Some(normalize(&file.parent()?.join(value.as_str()?))));
        let has_old_defaults =
            project_version.is_some_and(|major| major < FIRST_VERSION_WITH_NEW_DEFAULTS);
        if base_url.is_none() && !has_old_defaults && matches!(files, Files::Unchanged) {
            return None;
        }

        let mut config = self.links[0].1.as_object()?.clone();
        let mut options = config
            .get("compilerOptions")
            .and_then(Value::as_object)
            .cloned()
            .unwrap_or_default();
        if let Some(base_url) = &base_url {
            options.insert("baseUrl".into(), Value::Null);
            options.insert("paths".into(), self.absolute_paths(base_url));
        }
        if has_old_defaults {
            for (name, value) in [
                ("strict", json!(false)),
                ("types", json!(["*"])),
                ("noUncheckedSideEffectImports", json!(false)),
            ] {
                if self.option(name).is_none() {
                    options.insert(name.into(), value);
                }
            }
        }
        config.insert("compilerOptions".into(), options.into());
        match files {
            Files::Unchanged => {}
            Files::Only(files) => {
                config.insert("files".into(), json!(files));
            }
            Files::NotInherited => {
                config.insert("files".into(), json!([]));
                if self.takes_everything() {
                    config.insert("include".into(), json!(["**/*"]));
                }
            }
        }
        Some(config.into())
    }

    fn absolute_paths(&self, base_url: &Path) -> Value {
        let mut paths = Map::new();
        paths.insert("*".into(), json!([base_url.join("*")]));
        if let Some((_, Value::Object(aliases))) = self.option("paths") {
            for (alias, targets) in aliases {
                let targets: Vec<_> = targets
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(Value::as_str)
                    .map(|target| normalize(&base_url.join(target)))
                    .collect();
                paths.insert(alias.clone(), json!(targets));
            }
        }
        paths.into()
    }

    fn option(&self, name: &str) -> Option<(&Path, &Value)> {
        self.links.iter().find_map(|(file, config)| {
            let value = config.get("compilerOptions")?.get(name)?;
            Some((file.as_path(), value))
        })
    }
}

/// The major version of the TypeScript package the project itself uses.
pub fn project_typescript(directory: &Path, read: &impl Fn(&Path) -> Option<Value>) -> Option<u32> {
    let package = find_in_node_modules(directory, Path::new("typescript/package.json"))?;
    read(&package)?["version"]
        .as_str()?
        .split('.')
        .next()?
        .parse()
        .ok()
}

fn extended_by(config: &Value) -> Vec<&str> {
    match config.get("extends") {
        Some(Value::String(one)) => vec![one],
        Some(Value::Array(many)) => many.iter().filter_map(Value::as_str).collect(),
        _ => Vec::new(),
    }
}

fn resolve(from: &Path, name: &str) -> Option<PathBuf> {
    let directory = from.parent()?;
    if name.starts_with('.') || name.starts_with('/') {
        return with_json_extension(&normalize(&directory.join(name)));
    }
    find_in_node_modules(directory, Path::new(name))
        .or_else(|| find_in_node_modules(directory, Path::new(&format!("{name}.json"))))
        .and_then(|found| config_at(&found))
}

// A folder stands for the `tsconfig.json` inside it.
fn config_at(path: &Path) -> Option<PathBuf> {
    if path.is_dir() {
        return Some(path.join("tsconfig.json")).filter(|config| config.is_file());
    }
    with_json_extension(path)
}

fn with_json_extension(path: &Path) -> Option<PathBuf> {
    if path.is_file() {
        return Some(path.to_owned());
    }
    let mut name = path.file_name()?.to_owned();
    name.push(".json");
    Some(path.with_file_name(name)).filter(|candidate| candidate.is_file())
}

fn find_in_node_modules(directory: &Path, name: &Path) -> Option<PathBuf> {
    directory
        .ancestors()
        .map(|ancestor| ancestor.join("node_modules").join(name))
        .find(|candidate| candidate.exists())
}

pub(super) fn normalize(path: &Path) -> PathBuf {
    let mut normal = PathBuf::new();
    for part in path.components() {
        match part {
            std::path::Component::CurDir => {}
            std::path::Component::ParentDir => {
                normal.pop();
            }
            other => normal.push(other),
        }
    }
    normal
}

#[cfg(test)]
mod tests {
    use super::*;

    fn adjusted(config: &Value, version: u32) -> Option<Value> {
        let read = |_: &Path| Some(config.clone());
        ConfigChain::read(Path::new("/app/tsconfig.json"), &read)?
            .adjusted(Some(version), &Files::Unchanged)
    }

    #[test]
    fn base_url_becomes_absolute_paths() {
        let config = json!({
            "compilerOptions": { "baseUrl": "./src", "strict": true, "paths": { "@lib/*": ["../lib/*"] } }
        });
        let options = &adjusted(&config, 6).unwrap()["compilerOptions"];

        assert_eq!(options["baseUrl"], Value::Null);
        assert_eq!(
            options["paths"],
            json!({ "*": ["/app/src/*"], "@lib/*": ["/app/lib/*"] })
        );
        assert_eq!(options.get("types"), None);
    }

    #[test]
    fn old_defaults_return_only_where_the_project_is_silent() {
        let config = json!({ "compilerOptions": { "strict": true } });
        let options = &adjusted(&config, 5).unwrap()["compilerOptions"];

        assert_eq!(options["strict"], true);
        assert_eq!(options["types"], json!(["*"]));
        assert_eq!(options.get("paths"), None);
    }

    #[test]
    fn a_shorter_file_list_replaces_the_default_one() {
        let read = |_: &Path| Some(json!({}));
        let chain = ConfigChain::read(Path::new("/app/tsconfig.json"), &read).unwrap();
        let files = [PathBuf::from("/app/tool.ts")];

        assert!(chain.takes_everything());
        assert_eq!(
            chain.adjusted(Some(7), &Files::Only(&files)).unwrap()["files"],
            json!(["/app/tool.ts"])
        );
    }

    #[test]
    fn a_modern_config_stays_untouched() {
        assert!(adjusted(&json!({ "compilerOptions": { "strict": true } }), 7).is_none());
    }
}
