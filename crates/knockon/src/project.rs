use std::io;
use std::path::{Path, PathBuf};

/// The Git worktree that contains the folder, or the folder itself outside Git.
pub fn root_of(folder: &Path) -> io::Result<PathBuf> {
    let folder = folder.canonicalize().map_err(|error| {
        io::Error::new(
            error.kind(),
            format!("can't open {}: {error}", folder.display()),
        )
    })?;
    if !folder.is_dir() {
        return Err(io::Error::other(format!(
            "{} is not a folder",
            folder.display()
        )));
    }
    let root = folder
        .ancestors()
        .find(|ancestor| ancestor.join(".git").exists());
    Ok(root.unwrap_or(&folder).to_owned())
}
