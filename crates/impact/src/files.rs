use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use knockon_git::{Edit, Edits, GitError, Repository};

use crate::changes::EditedFile;
use crate::imports::{last_part, renews_a_name};
use crate::packages::package_of;
use crate::source::Source;

const CODE: [&str; 8] = ["ts", "tsx", "mts", "cts", "js", "jsx", "mjs", "cjs"];

pub fn is_code(file: &Path) -> bool {
    let extension = file.extension().and_then(|extension| extension.to_str());
    extension.is_some_and(|extension| CODE.contains(&extension))
}

/// Files that import one that was moved, deleted, or gets some of its names from elsewhere.
pub fn importers(
    repository: &Repository,
    edits: &Edits,
    files: &[EditedFile],
) -> Result<Vec<PathBuf>, GitError> {
    let has_moved = |edit: &Edit| {
        let mut old_path = edit.old_path.iter();
        old_path.any(|path| *path != edit.path || edit.new.is_none())
    };
    let moved = edits.files.iter().filter(|edit| has_moved(edit));
    let moved = moved.filter_map(|edit| edit.old_path.as_ref()?.to_str());
    let moved: BTreeSet<_> = moved.map(last_part).collect();
    let mut imports = Vec::new();
    for (edit, file) in edits.files.iter().zip(files) {
        let reaches_others =
            has_moved(edit) || passes_on_others(file) || renews_a_name(file, &moved);
        if let Some(path) = edit.old_path.as_deref().filter(|_| reaches_others) {
            imports.extend(ways_to_import(repository.root(), path));
        }
    }
    let found = repository.files_with_texts(&imports)?;
    Ok(code_in(repository, found))
}

/// Files in which some words appear, whatever they mean there.
pub fn that_mention(
    repository: &Repository,
    words: &BTreeSet<String>,
) -> Result<Vec<PathBuf>, GitError> {
    let words: Vec<_> = words.iter().cloned().collect();
    let found = repository.files_with_words(&words)?;
    Ok(code_in(repository, found))
}

pub fn code_in(repository: &Repository, files: Vec<PathBuf>) -> Vec<PathBuf> {
    let code = files.into_iter().filter(|file| is_code(file));
    code.map(|file| repository.root().join(file)).collect()
}

// Such as an edited `export * from './users'`, or a default export without a name.
fn passes_on_others(file: &EditedFile) -> bool {
    let is_export = |source: &Source, line: u32| {
        let text = source.line(line).trim_start();
        text.starts_with("export default") || (text.starts_with("export") && source.is_import(line))
    };
    let Some(old) = &file.old else { return false };
    let mut lines = file
        .replaced
        .iter()
        .flat_map(|replaced| replaced.old.clone());
    lines.any(|line| is_export(old, line))
}

/// How other files may name this one: `'./users'`, `'src/users/index.js'` or a package name.
fn ways_to_import(root: &Path, file: &Path) -> Vec<String> {
    let stem = file.file_stem().and_then(|stem| stem.to_str());
    let folder = file.parent().unwrap_or(Path::new(""));
    let mut names: Vec<_> = stem.map(|stem| format!("/{stem}")).into_iter().collect();
    if stem == Some("index") {
        let folder_name = folder.file_name().and_then(|name| name.to_str());
        if let Some(name) = folder_name {
            names.extend([format!("/{name}"), format!("@{name}")]);
        }
        names.extend(package_of(root, folder).map(|package| package.name));
        let own_folder = ["from '.", "from '..", "from \".", "from \"..", "/.."];
        names.extend(own_folder.map(str::to_owned));
    }
    names
        .iter()
        .flat_map(|name| {
            ["'", "\"", "/'", "/\"", ".js'", ".js\""].map(|end| format!("{name}{end}"))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_can_be_imported_in_many_ways() {
        let root = Path::new("/nowhere");
        let ways = ways_to_import(root, Path::new("src/users/index.ts"));
        for text in ["from './users'", "from \"src/users/index.js\""] {
            assert!(ways.iter().any(|way| text.contains(way)), "{text}");
        }
        assert!(!ways.iter().any(|way| "from './users/dto'".contains(way)));
        assert!(ways.iter().any(|way| "from '../..'".contains(way)));
    }
}
