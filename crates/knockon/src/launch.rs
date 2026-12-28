use std::fs::OpenOptions;
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::{env, io, thread};

use knockon_client::{LaunchDaemon, runtime_directory};
use knockon_protocol::Endpoint;

/// Where the project's daemon is, and how to start it.
pub fn daemon_of(root: &Path) -> (Endpoint, LaunchDaemon) {
    let endpoint = Endpoint::new(&runtime_directory(), root);
    let (project, log) = (root.to_owned(), endpoint.log.clone());
    (endpoint, Box::new(move || launch(&project, &log)))
}

fn launch(root: &PathBuf, log: &Path) -> io::Result<()> {
    if let Some(directory) = log.parent() {
        knockon_daemon::create_private_directory(directory)?;
    }
    let log = OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(true)
        .mode(0o600)
        .open(log)?;
    let mut daemon = Command::new(env::current_exe()?)
        .arg("daemon")
        .arg(root)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(log)
        .spawn()?;
    thread::spawn(move || daemon.wait());
    Ok(())
}
