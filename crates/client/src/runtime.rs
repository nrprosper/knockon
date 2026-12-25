use std::env;
use std::os::unix::fs::MetadataExt;
use std::path::PathBuf;

/// The user's private runtime directory, or a per-user folder in the temp directory.
pub fn runtime_directory() -> PathBuf {
    match env::var_os("XDG_RUNTIME_DIR") {
        Some(directory) if !directory.is_empty() => directory.into(),
        _ => {
            let owner = std::fs::metadata("/proc/self").map_or(0, |process| process.uid());
            env::temp_dir().join(format!("knockon-{owner}"))
        }
    }
}
