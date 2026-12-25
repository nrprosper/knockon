use std::path::Path;

use knockon_engine::Version;
use knockon_git::{Edits, GitError, Kind, Repository};

use crate::files::is_code;

/// The code as it was before the edits.
pub fn before(root: &Path, edits: &Edits) -> Version {
    let mut version = Version::default();
    for edit in &edits.files {
        if let (Some(path), Some(text)) = (&edit.old_path, &edit.old) {
            version.texts.insert(root.join(path), text.clone());
        }
        if edit.old_path.as_ref() != Some(&edit.path) && edit.new.is_some() {
            version.missing.push(root.join(&edit.path));
        }
    }
    version
}

/// The code as the next commit would hold it.
pub fn staged(repository: &Repository) -> Result<Version, GitError> {
    let root = repository.root();
    let mut version = Version::default();
    for change in repository.status()?.changes {
        if change.unstaged.is_none() || !is_code(&change.path) {
            continue;
        }
        match repository.staged_text(&change.path) {
            Some(text) if change.unstaged != Some(Kind::Untracked) => {
                version.texts.insert(root.join(&change.path), text);
            }
            _ => version.missing.push(root.join(&change.path)),
        }
    }
    Ok(version)
}
