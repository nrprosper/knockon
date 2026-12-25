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

use knockon_client::Client;
use knockon_protocol::{ClientMessage, Endpoint};
use rustix::event::{PollFd, PollFlags, Timespec, poll};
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

// Leaves out the codes for colours and positions, and all blanks.
fn readable(output: &str) -> String {
    let mut parts = output.split("\x1b[");
    let first = parts.next().unwrap_or_default().to_owned();
    let rest = parts.map(|part| {
        let end = part.find(|letter: char| ('@'..='~').contains(&letter));
        part.get(end.map_or(part.len(), |end| end + 1)..)
            .unwrap_or_default()
    });
    let text = first + &rest.collect::<String>();
    text.replace(' ', "")
}

impl Session {
    /// Opens a project without a daemon.
    fn start(name: &str, editor: &str) -> Self {
        Self::open(name, editor, &[("a.ts", "export {};\n")], false)
    }

    fn open(name: &str, editor: &str, files: &[(&str, &str)], has_daemon: bool) -> Self {
        // Sockets only work in folders with a short name.
        let folder = std::env::temp_dir().join(format!("knockon-{name}-{}", std::process::id()));
        fs::create_dir_all(folder.join("project")).unwrap();
        let project = folder.join("project").canonicalize().unwrap();
        let git = Command::new("git")
            .arg("-C")
            .arg(&project)
            .args(["init", "--quiet"])
            .status();
        assert!(git.unwrap().success());
        for (name, text) in files {
            fs::create_dir_all(project.join(name).parent().unwrap()).unwrap();
            fs::write(project.join(name), text).unwrap();
        }
        // A file instead of a folder keeps the daemon from starting.
        let runtime = folder.join("runtime");
        if has_daemon {
            fs::create_dir_all(&runtime).unwrap();
        } else {
            fs::write(&runtime, "").unwrap();
        }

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
        let engine = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/engine/tsc");
        let child = Command::new(env!("CARGO_BIN_EXE_knockon"))
            .arg(&project)
            .env("TERM", "xterm-256color")
            .env("XDG_RUNTIME_DIR", runtime)
            .env("XDG_STATE_HOME", folder.join("state"))
            .env("KNOCKON_ENGINE", engine)
            .env("SHELL", "/bin/sh")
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

    /// Waits for text, wherever it is drawn. Letters that are already there are skipped.
    fn wait_for(&mut self, text: &str) {
        let wanted = text.replace(' ', "");
        let deadline = Instant::now() + WAIT;
        let mut buffer = [0; 4096];
        while !readable(&self.shown).contains(&wanted) {
            let left = deadline.saturating_duration_since(Instant::now());
            let left = Timespec::try_from(left).unwrap();
            let mut waiting = [PollFd::new(&self.controller, PollFlags::IN)];
            if poll(&mut waiting, Some(&left)).unwrap() == 0 {
                panic!("{text:?} never showed: {}", readable(&self.shown));
            }
            let Ok(read) = self.controller.read(&mut buffer) else {
                panic!("knockon stopped before showing {text:?}");
            };
            let read = String::from_utf8_lossy(&buffer[..read]);
            self.shown.push_str(&read);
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
    // Nobody holds the other end any more.
    session.controller = File::open("/dev/null").unwrap();
    // A crash would show up as a signal instead of a code.
    assert_eq!(Session::exit(&mut session.child).code(), Some(1));
    fs::remove_dir_all(&session.folder).unwrap();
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

#[test]
fn finds_a_symbol_its_usages_and_the_error_in_a_change() {
    let files = [
        ("tsconfig.json", "{}"),
        (
            "price.ts",
            "export function totalPrice(count: number) {\n  return count * 5;\n}\n",
        ),
        (
            "shop.ts",
            "import { totalPrice } from './price';\ntotalPrice('two');\n",
        ),
    ];
    let mut session = Session::open("code", "none", &files, true);
    session.wait_for("ready");
    session.press("4");
    session.wait_for("TS2345");
    session.press("s");
    session.press("totalPr");
    // Often faster than the results.
    session.press("\r");
    // Only the engine can know the return type.
    session.wait_for("totalPrice(count: number): number");
    session.press("u");
    session.wait_for("declared");
    session.press("q");
    assert!(Session::exit(&mut session.child).success());

    session.stop_daemon();
    fs::remove_dir_all(&session.folder).unwrap();
}

#[test]
fn shows_what_an_edit_breaks_before_the_commit() {
    let price = "export function totalPrice(count: number) {\n  return count * 5;\n}\n";
    let files = [
        ("tsconfig.json", "{}"),
        ("price.ts", price),
        (
            "shop.ts",
            "import { totalPrice } from './price';\ntotalPrice(2);\n",
        ),
    ];
    let mut session = Session::open("impact", "none", &files, true);
    session.wait_for("ready");
    let project = session.commit();
    session.press("5");
    session.wait_for("the last commit");
    fs::write(
        project.join("price.ts"),
        price.replace("count: number", "count: string"),
    )
    .unwrap();
    session.wait_for("shop.ts:2");
    session.press("q");
    assert!(Session::exit(&mut session.child).success());

    session.stop_daemon();
    fs::remove_dir_all(&session.folder).unwrap();
}

#[test]
fn reads_an_app_and_warns_before_it_can_no_longer_start() {
    let common = "export declare function Module(options: object): ClassDecorator;\n\
                  export declare function Injectable(): ClassDecorator;\n\
                  export declare function Controller(path: string): ClassDecorator;\n\
                  export declare function Get(path?: string): MethodDecorator;\n";
    let module = "import { Module } from '@nestjs/common';\n\
                  import { Prices, Shop } from './shop';\n\
                  @Module({ controllers: [Shop], providers: [Prices] })\n\
                  export class ShopModule {}\n";
    let shop = "import { Controller, Get, Injectable } from '@nestjs/common';\n\
                @Injectable()\nexport class Prices {}\n\
                @Controller('shop')\nexport class Shop {\n  constructor(private prices: Prices) {}\n  \
                @Get('total')\n  total() {\n    return this.prices;\n  }\n}\n";
    let files = [
        (
            "tsconfig.json",
            r#"{ "compilerOptions": { "experimentalDecorators": true } }"#,
        ),
        (".gitignore", "node_modules\n"),
        (
            "node_modules/@nestjs/common/package.json",
            r#"{ "name": "@nestjs/common", "version": "1.0.0", "types": "index.d.ts" }"#,
        ),
        ("node_modules/@nestjs/common/index.d.ts", common),
        ("shop.module.ts", module),
        ("shop.ts", shop),
    ];
    let mut session = Session::open("nest", "none", &files, true);
    session.wait_for("ready");
    let project = session.commit();
    session.press("6");
    session.wait_for("/shop/total");
    session.press("5");
    session.wait_for("the last commit");
    let edited = module.replace("providers: [Prices]", "providers: []");
    fs::write(project.join("shop.module.ts"), edited).unwrap();
    session.wait_for("Prices for Shop in ShopModule");
    session.press("6");
    session.wait_for("1 missing provider");
    session.press("q");
    assert!(Session::exit(&mut session.child).success());

    session.stop_daemon();
    fs::remove_dir_all(&session.folder).unwrap();
}

#[test]
fn renames_only_after_a_preview_and_takes_it_back() {
    let price = "export function totalPrice(count: number) {\n  return count * 5;\n}\n";
    let shop = "import { totalPrice } from './price';\ntotalPrice(2);\n";
    let files = [
        ("tsconfig.json", "{}"),
        ("price.ts", price),
        ("shop.ts", shop),
    ];
    let mut session = Session::open("rename", "none", &files, true);
    session.wait_for("ready");
    let project = session.commit();
    let texts = || ["price.ts", "shop.ts"].map(|name| fs::read_to_string(project.join(name)));
    let texts = || texts().map(Result::unwrap);
    session.press("s");
    session.press("totalPrice\r");
    session.wait_for("totalPrice(count: number): number");
    session.press("R");
    session.wait_for("preview");
    session.press("\x15fullPrice\r");
    session.wait_for("Breaks nothing");
    assert_eq!(texts(), [price, shop]);
    session.press("y");
    session.wait_for("undoes it");
    let renamed = [price, shop].map(|text| text.replace("totalPrice", "fullPrice"));
    assert_eq!(texts(), renamed);
    session.press("U");
    // "Undo" is on screen already, and only the rest is drawn.
    session.wait_for("rename totalPrice to fullPrice");
    session.wait_for("Breaks nothing");
    session.press("y");
    session.wait_for("undoes it");
    assert_eq!(texts(), [price, shop]);
    session.press("q");
    assert!(Session::exit(&mut session.child).success());

    session.stop_daemon();
    fs::remove_dir_all(&session.folder).unwrap();
}

impl Session {
    fn commit(&self) -> PathBuf {
        let project = self.folder.join("project");
        let commit = "git add --all && git -c user.name=Ada -c user.email=ada@example.com \
                      -c commit.gpgSign=false commit --quiet --message 'chore: save'";
        let saved = Command::new("sh")
            .args(["-c", commit])
            .current_dir(&project)
            .status();
        assert!(saved.unwrap().success());
        project
    }

    fn stop_daemon(&self) {
        let project = self.folder.join("project").canonicalize().unwrap();
        let endpoint = Endpoint::new(&self.folder.join("runtime"), &project);
        if !endpoint.socket.exists() {
            return;
        }
        let client = Client::start(endpoint.clone(), "test", Box::new(|| Ok(())), |_| {});
        client.send(ClientMessage::Shutdown);
        let deadline = Instant::now() + WAIT;
        while endpoint.socket.exists() {
            assert!(Instant::now() < deadline, "the daemon is still running");
            thread::sleep(Duration::from_millis(5));
        }
    }
}

// A failed test must not leave a daemon behind.
impl Drop for Session {
    fn drop(&mut self) {
        if thread::panicking() {
            drop(self.child.kill());
            self.stop_daemon();
        }
    }
}

#[test]
fn a_shell_inside_takes_every_key_until_the_user_leaves() {
    let mut session = Session::start("shell", "none");
    session.wait_for("a.ts");
    session.press("7t");
    session.wait_for("ctrl+g");
    session.press("echo $((40 + 2))q\r");
    session.wait_for("42q");
    // Stops a program in the shell, and neither the shell nor knockon.
    session.press("sleep 60\r");
    session.press("\x03");
    session.press("echo $((50 + 5))\r");
    session.wait_for("55");
    session.press("\x07q");
    session.wait_for("Stop 1 program and quit?");
    session.press("\r");
    assert!(Session::exit(&mut session.child).success());
    fs::remove_dir_all(&session.folder).unwrap();
}

#[test]
fn runs_a_test_after_a_yes_and_leaves_nothing_behind() {
    let files = [
        ("package.json", r#"{"scripts": {"test": "jest"}}"#),
        ("a.spec.ts", "it('works', () => {});\n"),
        (
            "node_modules/.bin/jest",
            "#!/bin/sh\necho $$ > process\necho \"asked for $2\"\nsleep 60\n",
        ),
    ];
    let mut session = Session::open("tests", "none", &files, false);
    let project = session.folder.join("project");
    let jest = project.join("node_modules/.bin/jest");
    fs::set_permissions(jest, fs::Permissions::from_mode(0o755)).unwrap();
    session.wait_for("a.spec.ts");
    session.press("fa.spec\r");
    session.wait_for("line 1");
    session.press("T");
    session.wait_for("Run code of this project?");
    assert!(!project.join("process").exists());
    session.press("y");
    session.wait_for("asked for a.spec.ts");
    let process = fs::read_to_string(project.join("process")).unwrap();
    let process = Path::new("/proc").join(process.trim());
    assert!(process.exists());
    session.press("q");
    session.wait_for("Stop 1 program and quit?");
    session.press("\r");
    assert!(Session::exit(&mut session.child).success());
    assert!(!process.exists());
    fs::remove_dir_all(&session.folder).unwrap();
}
