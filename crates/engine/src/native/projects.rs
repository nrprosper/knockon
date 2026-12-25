use std::fs;
use std::path::{Path, PathBuf};

use crate::is_skipped;

const CONFIG_NAME: &str = "tsconfig.json";

/// Finds every `tsconfig.json` in the project, parents before children.
pub fn find_configs(root: &Path) -> Vec<PathBuf> {
    let mut found = Vec::new();
    let mut pending = vec![root.to_owned()];
    while let Some(directory) = pending.pop() {
        let Ok(entries) = fs::read_dir(&directory) else {
            continue;
        };
        for entry in entries.flatten() {
            let Ok(kind) = entry.file_type() else {
                continue;
            };
            let name = entry.file_name();
            if kind.is_dir() && !is_skipped(&name.to_string_lossy()) {
                pending.push(entry.path());
            } else if kind.is_file() && name == CONFIG_NAME {
                found.push(entry.path());
            }
        }
    }
    found.sort_by_key(|config| (config.components().count(), config.clone()));
    found
}
