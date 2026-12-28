use std::env;
use std::os::unix::fs::MetadataExt;
use std::path::PathBuf;

/// Where answers that must survive a restart are kept.
pub fn state_directory() -> Option<PathBuf> {
    match env::var_os("XDG_STATE_HOME") {
        Some(directory) if !directory.is_empty() => Some(directory.into()),
        _ => env::home_dir().map(|home| home.join(".local/state")),
    }
}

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
