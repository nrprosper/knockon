//! Runs the real program in a pseudo-terminal, for what only a real terminal can show.
#![allow(clippy::unwrap_used)]

use std::fs::{self, File};
use std::io::{Read, Write};
use std::os::fd::OwnedFd;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use rustix::fs::{Mode, OFlags, open};
use rustix::pty::{OpenptFlags, grantpt, openpt, ptsname, unlockpt};
use rustix::termios::{Winsize, tcsetwinsize};

const WAIT: Duration = Duration::from_secs(10);

struct Session {
    child: Child,
    controller: File,
    shown: String,
    folder: PathBuf,
}

impl Session {
    fn start(name: &str, editor: &str) -> Self {
        let folder = Path::new(env!("CARGO_TARGET_TMPDIR"))
            .join(format!("terminal-{name}-{}", std::process::id()));
        fs::create_dir_all(folder.join("project")).unwrap();
        let project = folder.join("project").canonicalize().unwrap();
        let git = Command::new("git")
            .arg("-C")
            .arg(&project)
            .args(["init", "--quiet"])
            .status();
        assert!(git.unwrap().success());
        fs::write(project.join("a.ts"), "export {};\n").unwrap();
        // A file instead of a folder keeps the daemon from starting.
        let runtime = folder.join("runtime");
        fs::write(&runtime, "").unwrap();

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
        let terminal: OwnedFd = open(path.as_c_str(), flags, Mode::empty()).unwrap();
        let child = Command::new(env!("CARGO_BIN_EXE_knockon"))
            .arg(&project)
            .env("TERM", "xterm-256color")
            .env("XDG_RUNTIME_DIR", runtime)
            .env("EDITOR", folder.join(editor))
            .env_remove("VISUAL")
            .stdin(Stdio::from(terminal.try_clone().unwrap()))
            .stdout(Stdio::from(terminal.try_clone().unwrap()))
            .stderr(Stdio::from(terminal))
            .spawn()
            .unwrap();
        Self {
            child,
            controller: File::from(controller),
            shown: String::new(),
            folder,
        }
    }

    fn wait_for(&mut self, text: &str) {
        let mut buffer = [0; 4096];
        while !self.shown.contains(text) {
            let Ok(read) = self.controller.read(&mut buffer) else {
                panic!("knockon stopped before showing {text:?}: {:?}", self.shown);
            };
            self.shown
                .push_str(&String::from_utf8_lossy(&buffer[..read]));
        }
        self.shown.clear();
    }

    fn press(&mut self, keys: &str) {
        self.controller.write_all(keys.as_bytes()).unwrap();
    }

    fn exit(child: &mut Child) -> ExitStatus {
        let deadline = Instant::now() + WAIT;
        loop {
            if let Some(status) = child.try_wait().unwrap() {
                return status;
            }
            if Instant::now() > deadline {
                child.kill().unwrap();
                panic!("knockon is still running");
            }
            thread::sleep(Duration::from_millis(10));
        }
    }
}

#[test]
fn leaves_quietly_when_the_terminal_is_gone() {
    let mut session = Session::start("gone", "none");
    session.wait_for("a.ts");
    let Session {
        mut child,
        controller,
        folder,
        ..
    } = session;
    drop(controller);
    // A crash would show up as a signal instead of a code.
    assert_eq!(Session::exit(&mut child).code(), Some(1));
    fs::remove_dir_all(folder).unwrap();
}

#[test]
fn an_editor_gets_every_key_and_then_gives_the_screen_back() {
    let mut session = Session::start("editor", "editor");
    let editor = session.folder.join("editor");
    let typed = session.folder.join("typed");
    let script = format!(
        "#!/bin/sh\necho editing\nread words\necho \"$words\" > '{}'\n",
        typed.display()
    );
    fs::write(&editor, script).unwrap();
    fs::set_permissions(&editor, fs::Permissions::from_mode(0o755)).unwrap();

    session.wait_for("a.ts");
    session.press("e");
    session.wait_for("editing");
    session.press("quit q ? 1 2 3\n");
    session.wait_for("a.ts");
    assert_eq!(fs::read_to_string(typed).unwrap(), "quit q ? 1 2 3\n");
    session.press("q");
    assert!(Session::exit(&mut session.child).success());
    fs::remove_dir_all(&session.folder).unwrap();
}
