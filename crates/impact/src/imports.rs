use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use crate::changes::EditedFile;
use crate::source::Source;

const KEYWORDS: [&str; 6] = ["import", "export", "type", "as", "from", "default"];

/// Whether code that wasn't edited now gets one of its names from another file.
///
/// Imports that only follow a moved file still mean the same.
pub fn renews_a_name(file: &EditedFile, moved: &BTreeSet<&str>) -> bool {
    let (Some(old), Some(new)) = (&file.old, &file.new) else {
        return false;
    };
    let is_edited = |line| {
        let mut edits = file.replaced.iter();
        edits.any(|replaced| replaced.new.contains(&line))
    };
    let (before, now) = (names(old), names(new));
    let mut renewed: BTreeSet<_> = before.keys().chain(now.keys()).collect();
    renewed.retain(|name| {
        let modules = [before.get(*name), now.get(*name)];
        let follows = modules
            .iter()
            .all(|module| module.is_some_and(|module| moved.contains(last_part(module))));
        modules[0] != modules[1] && !follows
    });
    if renewed.is_empty() {
        return false;
    }
    let mut kept = (1..=new.line_count()).filter(|line| !new.is_import(*line) && !is_edited(*line));
    kept.any(|line| words(new.line(line)).any(|word| renewed.contains(&word.to_owned())))
}

/// The part of a path that a moved file usually keeps: `users` in `./shop/users.js`.
pub fn last_part(path: &str) -> &str {
    let path = Path::new(path);
    let stem = |path: &Path| path.file_stem()?.to_str().map(str::len);
    let name = match path.file_stem().and_then(|stem| stem.to_str()) {
        Some("index") => path.parent().unwrap_or(path),
        _ => path,
    };
    let length = stem(name).unwrap_or(0);
    let name = name.file_name().and_then(|name| name.to_str());
    name.map_or("", |name| &name[..length])
}

/// Every imported name with the text that says where it comes from.
fn names(source: &Source) -> BTreeMap<String, String> {
    let mut found = BTreeMap::new();
    for lines in source.imports() {
        let text: Vec<_> = lines.clone().map(|line| source.line(line)).collect();
        let text = text.join(" ");
        let mut parts = text.split(['\'', '"']);
        let (Some(clause), Some(module)) = (parts.next(), parts.next()) else {
            continue;
        };
        let names = words(clause).filter(|word| !KEYWORDS.contains(word));
        found.extend(names.map(|name| (name.to_owned(), module.to_owned())));
    }
    found
}

fn words(text: &str) -> impl Iterator<Item = &str> {
    let words = text.split(|letter: char| !(letter.is_alphanumeric() || "_$".contains(letter)));
    words.filter(|word| !word.is_empty())
}

#[cfg(test)]
mod tests {
    use knockon_git::Replaced;

    use super::*;

    fn renews(old: &str, new: &str, moved: &[&str]) -> bool {
        let code = "\n\nlet user: User;\n";
        let source = |text: &str| Some(Source::new(format!("{text}{code}"), Vec::new()));
        let file = EditedFile {
            old: source(old),
            new: source(new),
            replaced: vec![Replaced {
                old: 1..2,
                new: 1..2,
            }],
            ..EditedFile::default()
        };
        renews_a_name(&file, &moved.iter().copied().collect())
    }

    #[test]
    fn a_name_can_come_from_another_file() {
        let old = "import { User } from './user';";
        assert!(renews(old, "import { User } from './admin';", &[]));
        assert!(renews(old, "import { Admin as User } from './admin';", &[]));
        assert!(renews("", old, &[]), "it hides a global name");
    }

    #[test]
    fn other_edits_of_imports_change_no_name() {
        let old = "import { User } from './user';";
        assert!(!renews(old, "import { Role, User } from './user';", &[]));
        assert!(!renews(old, "import type { User } from \"./user\";", &[]));
        assert!(!renews(
            old,
            "import { User } from './shop/user';",
            &["user"]
        ));
    }

    #[test]
    fn a_moved_file_keeps_the_last_part_of_its_path() {
        for path in ["./shop/users.js", "src/users.ts", "../users/index", "users"] {
            assert_eq!(last_part(path), "users", "{path}");
        }
    }
}
