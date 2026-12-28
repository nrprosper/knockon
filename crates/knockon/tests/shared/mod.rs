use std::fs::{self, File};
use std::os::fd::OwnedFd;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::thread;
use std::time::{Duration, Instant};

use knockon_client::Client;
use knockon_protocol::{ClientMessage, Endpoint};
use rustix::fs::{Mode, OFlags, open};
use rustix::pty::{OpenptFlags, grantpt, openpt, ptsname, unlockpt};
use rustix::termios::{Winsize, tcsetwinsize};

pub const WAIT: Duration = Duration::from_secs(10);

/// Both ends of a new terminal. The first one belongs to whoever types.
pub fn open_terminal() -> (File, OwnedFd) {
    let controller =
        openpt(OpenptFlags::RDWR | OpenptFlags::NOCTTY | OpenptFlags::CLOEXEC).unwrap();
    grantpt(&controller).unwrap();
    unlockpt(&controller).unwrap();
    let size = Winsize {
        ws_row: 24,
        ws_col: 100,
        ws_xpixel: 0,
        ws_ypixel: 0,
    };
    tcsetwinsize(&controller, size).unwrap();
    let path = ptsname(&controller, Vec::new()).unwrap();
    let flags = OFlags::RDWR | OFlags::NOCTTY | OFlags::CLOEXEC;
    let terminal = open(path.as_c_str(), flags, Mode::empty()).unwrap();
    (File::from(controller), terminal)
}

/// The program with its sockets and records in a folder of the test.
pub fn knockon(folder: &Path) -> Command {
    let engine = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/engine/tsc");
    let mut command = Command::new(env!("CARGO_BIN_EXE_knockon"));
    command
        .env("TERM", "xterm-256color")
        .env("XDG_RUNTIME_DIR", folder.join("runtime"))
        .env("XDG_STATE_HOME", folder.join("state"))
        .env("KNOCKON_ENGINE", engine);
    command
}

/// Sockets only work in folders with a short name.
pub fn new_folder(name: &str) -> PathBuf {
    let folder = std::env::temp_dir().join(format!("knockon-{name}-{}", std::process::id()));
    fs::create_dir_all(folder.join("project")).unwrap();
    folder.canonicalize().unwrap()
}

pub fn tell_daemon(folder: &Path, root: &Path, message: ClientMessage) {
    let endpoint = Endpoint::new(&folder.join("runtime"), root);
    let client = Client::start(endpoint, "test", Box::new(|| Ok(())), |_| {});
    client.send(message);
}

pub fn stop_daemon(folder: &Path) {
    stop_daemon_of(folder, &folder.join("project"));
}

/// Copies of the project can have daemons too.
pub fn stop_daemon_of(folder: &Path, root: &Path) {
    let endpoint = Endpoint::new(&folder.join("runtime"), root);
    if !endpoint.socket.exists() {
        return;
    }
    tell_daemon(folder, root, ClientMessage::Shutdown);
    let deadline = Instant::now() + WAIT;
    while endpoint.socket.exists() {
        assert!(Instant::now() < deadline, "the daemon is still running");
        thread::sleep(Duration::from_millis(5));
    }
}
