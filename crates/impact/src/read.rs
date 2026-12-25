use std::path::Path;

use knockon_engine::{Cancel, CodeEngine, Version};
use knockon_git::{Edits, Repository};

use crate::changes::EditedFile;
use crate::error::ImpactError;
use crate::source::Source;

/// Reads what every edited file declares, before and now.
pub fn read(
    engine: &dyn CodeEngine,
    repository: &Repository,
    edits: &Edits,
    now: Option<&Version>,
    cancel: &Cancel,
) -> Result<Vec<EditedFile>, ImpactError> {
    let root = repository.root();
    let mut files = Vec::with_capacity(edits.files.len());
    let mut texts: Vec<(&Path, &str)> = Vec::new();
    for edit in &edits.files {
        let path = root.join(&edit.path);
        let mut file = EditedFile {
            old_path: edit.old_path.as_ref().map(|path| root.join(path)),
            replaced: edit.replaced.clone(),
            ..EditedFile::default()
        };
        if let Some(old) = &edit.old {
            texts.push((edit.old_path.as_ref().unwrap_or(&edit.path), old));
        }
        // Reading the text is faster than asking for a file that just changed.
        if let Some(new) = &edit.new {
            texts.push((&edit.path, new));
        }
        if edit.new.is_some() && now.is_some_and(|now| now.texts.contains_key(&path)) {
            let text = std::fs::read(&path).unwrap_or_default();
            let text = String::from_utf8_lossy(&text).into_owned();
            let declarations = if path.is_file() {
                engine.declarations(&path, cancel)?
            } else {
                Vec::new()
            };
            file.disk = Some(Source::new(text, declarations));
            file.unstaged = repository.unstaged_lines(&edit.path)?;
        }
        file.path = path;
        files.push(file);
    }
    let mut found = engine.declarations_in(&texts, cancel)?.into_iter();
    for (file, edit) in files.iter_mut().zip(&edits.files) {
        if let Some(old) = &edit.old {
            file.old = Some(Source::new(old.clone(), found.next().unwrap_or_default()));
        }
        if let Some(new) = &edit.new {
            file.new = Some(Source::new(new.clone(), found.next().unwrap_or_default()));
        }
    }
    Ok(files)
}
