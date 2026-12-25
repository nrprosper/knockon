use std::fs::OpenOptions;
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::{env, io, thread};

use knockon_client::{Client, runtime_directory};
use knockon_protocol::Endpoint;

pub fn run(root: &Path) -> io::Result<()> {
    let name = root
        .file_name()
        .unwrap_or(root.as_os_str())
        .to_string_lossy()
        .into_owned();
    let endpoint = Endpoint::new(&runtime_directory(), root);
    let (root, log) = (root.to_owned(), endpoint.log.clone());
    let launch = Box::new(move || launch_daemon(&root, &log));
    knockon_tui::run(name, |on_event| {
        Client::start(endpoint, "tui", launch, on_event)
    })
}

fn launch_daemon(root: &PathBuf, log: &Path) -> io::Result<()> {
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
