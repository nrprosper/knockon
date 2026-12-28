//! Finds the file that an import path means, and writes such paths.

use std::path::{Component, Path, PathBuf};

use crate::project::is_code;

const ENDINGS: [&str; 9] = ["ts", "tsx", "d.ts", "mts", "cts", "js", "jsx", "mjs", "cjs"];

/// `a/./b/../c` is `a/c`.
pub fn tidy(path: &Path) -> PathBuf {
    let mut tidy = PathBuf::new();
    for part in path.components() {
        match part {
            Component::CurDir => {}
            Component::ParentDir => drop(tidy.pop()),
            part => tidy.push(part),
        }
    }
    tidy
}

/// The file behind a path without its ending, or the index of a folder.
pub fn resolve(path: &Path) -> Option<PathBuf> {
    let path = tidy(path);
    if path.is_file() {
        return Some(path);
    }
    let with_ending = |path: &Path| {
        let candidates = ENDINGS.iter().map(|ending| add_ending(path, ending));
        candidates.into_iter().find(|file| file.is_file())
    };
    with_ending(&path)
        // `./user.js` can stand for `user.ts`.
        .or_else(|| with_ending(&path.with_extension("")).filter(|_| is_code(&path)))
        .or_else(|| with_ending(&path.join("index")))
}

/// The path from one folder to a file, with as much of its name as the old path had.
pub fn relative(folder: &Path, file: &Path, old: &str) -> String {
    let file = shortened(file, old);
    let shared = folder
        .components()
        .zip(file.components())
        .take_while(|(one, other)| one == other)
        .count();
    let up = folder.components().count() - shared;
    let mut parts = vec!["..".to_owned(); up];
    if up == 0 {
        parts.push(".".to_owned());
    }
    let down = file.components().skip(shared);
    parts.extend(down.map(|part| part.as_os_str().to_string_lossy().into_owned()));
    parts.join("/")
}

/// The file's path, without the ending or `index` when the old path had none.
pub fn shortened(file: &Path, old: &str) -> PathBuf {
    let name = old.rsplit('/').next().unwrap_or_default();
    let Some(own) = file.file_name().and_then(|name| name.to_str()) else {
        return file.to_owned();
    };
    let mut endings = ENDINGS.to_vec();
    endings.sort_by_key(|ending| std::cmp::Reverse(ending.len()));
    let bare = |name: &str| {
        let ending = endings.iter().find_map(|ending| {
            let rest = name.strip_suffix(ending)?.strip_suffix('.')?;
            Some((rest.to_owned(), (*ending).to_owned()))
        });
        ending.unwrap_or_else(|| (name.to_owned(), String::new()))
    };
    let ((stem, ending), (old_stem, old_ending)) = (bare(own), bare(name));
    if old_ending.is_empty() && stem == "index" && old_stem != "index" {
        return file.parent().unwrap_or(file).to_owned();
    }
    match (old_ending.as_str(), ending.as_str()) {
        ("", _) => file.with_file_name(stem),
        // It keeps saying `.js` for a TypeScript file.
        (old, _) => file.with_file_name(format!("{stem}.{old}")),
    }
}

fn add_ending(path: &Path, ending: &str) -> PathBuf {
    let mut path = path.as_os_str().to_owned();
    path.push(".");
    path.push(ending);
    path.into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_path_keeps_the_style_of_the_old_one() {
        let from =
            |folder: &str, file: &str, old: &str| relative(Path::new(folder), Path::new(file), old);
        assert_eq!(from("/p/src", "/p/src/user.ts", "../user"), "./user");
        assert_eq!(from("/p/test", "/p/src/user.ts", "./user"), "../src/user");
        assert_eq!(
            from("/p/test", "/p/src/user.ts", "./user.js"),
            "../src/user.js"
        );
        assert_eq!(from("/p", "/p/users/index.ts", "../users"), "./users");
        assert_eq!(
            from("/p", "/p/users/index.ts", "../users/index"),
            "./users/index"
        );
        assert_eq!(from("/p/users", "/p/users/index.ts", ".."), ".");
        assert_eq!(from("/p", "/p/data.json", "../data.json"), "./data.json");
        assert_eq!(
            from("/p", "/p/user.service.ts", "../user.service"),
            "./user.service"
        );
    }
}
