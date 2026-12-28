//! Runs the real program in a pseudo-terminal, for what only a real terminal can show.
#![allow(clippy::unwrap_used)]

use std::fs::{self, File};
use std::io::{Read, Write};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use rustix::event::{PollFd, PollFlags, Timespec, poll};

mod shared;

use shared::WAIT;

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
        Self::open_as(name, files, has_daemon, |knockon, folder| {
            knockon.env("EDITOR", folder.join(editor));
        })
    }

    fn open_as(
        name: &str,
        files: &[(&str, &str)],
        has_daemon: bool,
        set_up: impl FnOnce(&mut Command, &Path),
    ) -> Self {
        let folder = shared::new_folder(name);
        let project = folder.join("project");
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

        let (controller, terminal) = shared::open_terminal();
        let mut knockon = shared::knockon(&folder);
        knockon.env_remove("VISUAL").env_remove("EDITOR");
        set_up(&mut knockon, &folder);
        let child = knockon
            .arg(&project)
            .env("SHELL", "/bin/sh")
            .stdin(Stdio::from(terminal.try_clone().unwrap()))
            .stdout(Stdio::from(terminal.try_clone().unwrap()))
            .stderr(Stdio::from(terminal))
            .spawn()
            .unwrap();
        Self {
            child,
            controller,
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

/// Opens a project for somebody who set no editor and has WebStorm.
fn without_an_editor(name: &str, screen: &str) -> Session {
    let mut session = Session::open_as(name, &[("a.ts", "export {};\n")], false, |knockon, at| {
        let programs = at.join("programs");
        fs::create_dir_all(&programs).unwrap();
        let script = format!(
            "#!/bin/sh\necho \"$@\" > '{}'\n",
            at.join("opened").display()
        );
        fs::write(programs.join("webstorm"), script).unwrap();
        let executable = fs::Permissions::from_mode(0o755);
        fs::set_permissions(programs.join("webstorm"), executable).unwrap();
        let path = format!("{}:/usr/bin:/bin", programs.display());
        knockon.env("PATH", path).env("DISPLAY", screen);
        knockon.env_remove("WAYLAND_DISPLAY");
    });
    session.wait_for("a.ts");
    session.press("e");
    session
}

#[test]
fn finds_an_installed_editor_when_none_is_set() {
    let mut session = without_an_editor("found-editor", ":0");
    session.wait_for("in WebStorm");
    let opened = session.folder.join("opened");
    let deadline = Instant::now() + WAIT;
    while !fs::read_to_string(&opened).is_ok_and(|text| text.contains("project/a.ts")) {
        assert!(Instant::now() < deadline, "WebStorm never got the file");
        thread::sleep(Duration::from_millis(10));
    }
    session.press("q");
    assert!(Session::exit(&mut session.child).success());
    fs::remove_dir_all(&session.folder).unwrap();
}

#[test]
fn opens_no_window_without_a_screen() {
    let mut session = without_an_editor("no-screen", "");
    session.wait_for("set $EDITOR");
    assert!(!session.folder.join("opened").exists());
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
        shared::stop_daemon(&self.folder);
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
