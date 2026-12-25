use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use super::config::ConfigChain;

/// Shortens the file list of configs that would also take the files of projects below them.
///
/// Each file then loads once, with its nearest config, as editors do.
pub fn shorten(
    projects: &[(ConfigChain, PathBuf)],
    files_of: &impl Fn(&Path) -> Option<Vec<PathBuf>>,
) -> HashMap<PathBuf, Vec<PathBuf>> {
    let mut shortened = HashMap::new();
    for (chain, config) in projects {
        if !chain.takes_everything() {
            continue;
        }
        let below: Vec<_> = projects
            .iter()
            .filter(|(_, other)| is_below(other, config))
            .collect();
        if below.is_empty() {
            continue;
        }
        let Some(mut files) = files_of(config) else {
            continue;
        };
        let taken: HashSet<_> = below
            .iter()
            .filter_map(|(_, other)| files_of(other))
            .flatten()
            .collect();
        files.retain(|file| !taken.contains(file));
        shortened.insert(config.clone(), files);
    }
    shortened
}

fn is_below(config: &Path, other: &Path) -> bool {
    let (folder, other) = (config.parent(), other.parent());
    folder != other
        && folder
            .zip(other)
            .is_some_and(|(folder, other)| folder.starts_with(other))
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn project(config: &str, content: &serde_json::Value) -> (ConfigChain, PathBuf) {
        let config = PathBuf::from(config);
        let chain = ConfigChain::read(&config, &|_| Some(content.clone())).unwrap();
        (chain, config)
    }

    fn files_of(config: &Path) -> Option<Vec<PathBuf>> {
        let files: &[&str] = match config.to_str()? {
            "/repo/tsconfig.json" => &[
                "/repo/tool.ts",
                "/repo/api/main.ts",
                "/repo/api/main.spec.ts",
            ],
            _ => &["/repo/api/main.ts"],
        };
        Some(files.iter().map(PathBuf::from).collect())
    }

    #[test]
    fn the_root_keeps_only_what_no_package_owns() {
        let projects = [
            project("/repo/tsconfig.json", &json!({})),
            project("/repo/api/tsconfig.json", &json!({})),
        ];
        let shortened = shorten(&projects, &files_of);

        let root = &shortened[Path::new("/repo/tsconfig.json")];
        assert_eq!(
            root,
            &[
                PathBuf::from("/repo/tool.ts"),
                PathBuf::from("/repo/api/main.spec.ts")
            ]
        );
        assert_eq!(shortened.len(), 1);
    }

    #[test]
    fn a_config_that_names_its_files_keeps_them() {
        let projects = [
            project("/repo/tsconfig.json", &json!({ "include": ["."] })),
            project("/repo/api/tsconfig.json", &json!({})),
        ];
        assert!(shorten(&projects, &files_of).is_empty());
    }
}
