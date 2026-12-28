//! Writes a plan to disk. Either all of it happens, or none of it.

use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use rustix::fs::{CWD, RenameFlags, renameat_with};

use crate::error::{RefactorError, Result, refuse};
use crate::plan::{FileChange, Move, Plan};

/// Refuses when a file isn't as it was in the preview. Returns the folders that were made.
pub fn write(plan: &Plan, root: &Path) -> Result<Vec<PathBuf>> {
    let short = |file: &Path| {
        file.strip_prefix(root)
            .unwrap_or(file)
            .display()
            .to_string()
    };
    for change in &plan.files {
        if !fs::read(&change.path).is_ok_and(|text| text == change.old.as_bytes()) {
            let file = short(&change.path);
            return refuse(format!(
                "{file} was edited in the meantime. Nothing was changed"
            ));
        }
    }
    if let Some(moved) = &plan.moved {
        if fs::symlink_metadata(&moved.to).is_ok() {
            let to = short(&moved.to);
            return refuse(format!("{to} already exists. Nothing was changed"));
        }
        if !moved.from.exists() {
            let from = short(&moved.from);
            return refuse(format!("{from} is gone. Nothing was changed"));
        }
    }
    let mut written = Vec::new();
    let result = write_all(plan, &mut written);
    if let Err(error) = result {
        let failed = written
            .iter()
            .filter(|change| replace(&change.path, &change.old).is_err());
        let failed: Vec<_> = failed.map(|change| short(&change.path)).collect();
        if !failed.is_empty() {
            let files = failed.join(", ");
            return refuse(format!(
                "{error}. These files couldn't be put back: {files}"
            ));
        }
        return Err(error);
    }
    result
}

fn write_all<'a>(plan: &'a Plan, written: &mut Vec<&'a FileChange>) -> Result<Vec<PathBuf>> {
    for change in &plan.files {
        replace(&change.path, &change.new)?;
        written.push(change);
    }
    let Some(moved) = &plan.moved else {
        return Ok(Vec::new());
    };
    let made = make_folders(&moved.to)?;
    if let Err(error) = rename(moved) {
        remove_empty(&made);
        return Err(error);
    }
    if plan.is_undo {
        remove_empty(&moved.made);
    }
    Ok(made)
}

// The old file stays complete until the new one takes its place.
fn replace(file: &Path, text: &str) -> io::Result<()> {
    let name = file.file_name().unwrap_or_default().to_string_lossy();
    let temporary = file.with_file_name(format!(".{name}.knockon-{}", std::process::id()));
    let result = (|| {
        let mut options = OpenOptions::new();
        let mut output = options.write(true).create_new(true).open(&temporary)?;
        output.write_all(text.as_bytes())?;
        output.set_permissions(fs::metadata(file)?.permissions())?;
        fs::rename(&temporary, file)
    })();
    if result.is_err() {
        let _ = fs::remove_file(&temporary);
    }
    result
}

// Never writes over something that appeared a moment ago.
fn rename(moved: &Move) -> Result<()> {
    renameat_with(CWD, &moved.from, CWD, &moved.to, RenameFlags::NOREPLACE)
        .map_err(|error| RefactorError::Io(error.into()))
}

fn make_folders(file: &Path) -> io::Result<Vec<PathBuf>> {
    let folders = file.ancestors().skip(1);
    let missing: Vec<_> = folders.take_while(|folder| !folder.exists()).collect();
    if let Some(folder) = missing.first() {
        fs::create_dir_all(folder)?;
    }
    Ok(missing.into_iter().map(Path::to_owned).collect())
}

fn remove_empty(folders: &[PathBuf]) {
    for folder in folders {
        let _ = fs::remove_dir(folder);
    }
}
