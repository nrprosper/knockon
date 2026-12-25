use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use knockon_engine::{Cancel, CodeEngine};
use knockon_git::Repository;

use crate::error::ImpactError;
use crate::files::code_in;

pub struct Package {
    pub name: String,
    /// Counts from the project's root.
    pub folder: PathBuf,
}

/// The package that a folder belongs to.
pub fn package_of(root: &Path, folder: &Path) -> Option<Package> {
    folder.ancestors().find_map(|folder| {
        let text = std::fs::read_to_string(root.join(folder).join("package.json")).ok()?;
        Some(Package {
            name: name_in(&text)?.to_owned(),
            folder: folder.to_owned(),
        })
    })
}

// Only the first name matters, which is the package's own unless someone sorted the file oddly.
fn name_in(text: &str) -> Option<&str> {
    let (_, rest) = text.split_once("\"name\"")?;
    let (_, rest) = rest.split_once('"')?;
    let (name, _) = rest.split_once('"')?;
    Some(name).filter(|name| !name.is_empty())
}

/// Finds edited packages that others read from their build output, where the edits aren't yet.
pub fn unseen(
    engine: &dyn CodeEngine,
    repository: &Repository,
    edited: &[PathBuf],
    cancel: &Cancel,
) -> Result<Vec<String>, ImpactError> {
    let root = repository.root();
    let mut packages = BTreeMap::new();
    for file in edited {
        let path = file.strip_prefix(root).unwrap_or(file);
        let package = package_of(root, path.parent().unwrap_or(Path::new("")));
        if let Some(package) = package.filter(|package| package.folder != Path::new("")) {
            packages
                .entry(package.name)
                .or_insert((package.folder, file));
        }
    }
    let mut unseen = Vec::new();
    for (name, (folder, file)) in packages {
        let ways =
            ["'", "\""].map(|quote| [format!("{quote}{name}{quote}"), format!("{quote}{name}/")]);
        let users = code_in(repository, repository.files_with_texts(&ways.concat())?);
        let folder = root.join(folder);
        let user = users.into_iter().find(|user| !user.starts_with(&folder));
        if let Some(user) = user
            && !engine.sees(&user, file, cancel)?
        {
            unseen.push(name);
        }
    }
    Ok(unseen)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_name_of_a_package() {
        let text = r#"{ "version": "1.0.0", "name" : "@shop/users" }"#;
        assert_eq!(name_in(text), Some("@shop/users"));
        assert_eq!(name_in("{}"), None);
    }
}
