use std::fs::{self, DirBuilder, File, OpenOptions};
use std::io;
use std::os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::Path;
use std::thread;
use std::time::{Duration, Instant};

use knockon_protocol::Endpoint;
use rustix::fs::{FlockOperation, flock};
use rustix::io::Errno;

const PATIENCE: Duration = Duration::from_secs(1);
const TICK: Duration = Duration::from_millis(5);

/// The socket of a running daemon. The lock is held for as long as this lives.
pub struct Claim {
    pub listener: UnixListener,
    endpoint: Endpoint,
    _lock: File,
}

impl Claim {
    /// Returns `None` when another daemon already serves this project.
    pub fn acquire(endpoint: &Endpoint) -> io::Result<Option<Self>> {
        create_private_directory(&endpoint.directory)?;
        let lock = OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .mode(0o600)
            .open(&endpoint.lock)?;
        let deadline = Instant::now() + PATIENCE;
        loop {
            match flock(&lock, FlockOperation::NonBlockingLockExclusive) {
                Ok(()) => break,
                // Without a socket, the other daemon is only just starting or stopping.
                Err(Errno::WOULDBLOCK)
                    if !endpoint.socket.exists() && Instant::now() < deadline =>
                {
                    thread::sleep(TICK);
                }
                Err(Errno::WOULDBLOCK) => return Ok(None),
                Err(error) => return Err(error.into()),
            }
        }
        remove_if_present(&endpoint.socket)?;
        let listener = UnixListener::bind(&endpoint.socket)?;
        Ok(Some(Self {
            listener,
            endpoint: endpoint.clone(),
            _lock: lock,
        }))
    }
}

impl Drop for Claim {
    fn drop(&mut self) {
        let _ = remove_if_present(&self.endpoint.socket);
    }
}

pub fn is_same_user(stream: &UnixStream) -> bool {
    rustix::net::sockopt::socket_peercred(stream)
        .is_ok_and(|peer| peer.uid == rustix::process::geteuid())
}

pub fn create_private_directory(directory: &Path) -> io::Result<()> {
    DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(directory)?;
    let metadata = fs::symlink_metadata(directory)?;
    let private = metadata.is_dir()
        && metadata.uid() == rustix::process::geteuid().as_raw()
        && metadata.mode() & 0o077 == 0;
    if private {
        return Ok(());
    }
    let message = format!(
        "{} must be a directory only you can access",
        directory.display()
    );
    Err(io::Error::new(io::ErrorKind::PermissionDenied, message))
}

fn remove_if_present(path: &Path) -> io::Result<()> {
    match fs::remove_file(path) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    }
}
