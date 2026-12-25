use std::path::PathBuf;
use std::{env, io};

/// Finds the TypeScript engine that was installed with knockon. It is never downloaded here.
pub fn executable() -> io::Result<PathBuf> {
    if let Some(chosen) = env::var_os("KNOCKON_ENGINE") {
        return Ok(chosen.into());
    }
    let binary = env::current_exe()?;
    let places = ["engine/tsc", "../engine/tsc", "../lib/knockon/tsc"];
    places
        .iter()
        .filter_map(|place| Some(binary.parent()?.join(place)))
        .find(|candidate| candidate.is_file())
        .ok_or_else(|| io::Error::other("the TypeScript engine is missing, reinstall knockon"))
}
