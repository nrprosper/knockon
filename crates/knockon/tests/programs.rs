//! Runs programs in terminals of their own, started by the real binary.
#![allow(clippy::unwrap_used)]

use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver};
use std::time::{Duration, Instant};
use std::{env, fs, process, thread};

use knockon_run::{Exit, Program, Size, Terminal, TerminalEvent};

const WAIT: Duration = Duration::from_secs(10);
const SIZE: Size = Size {
    rows: 10,
    columns: 60,
};

struct Running {
    terminal: Terminal,
    events: Receiver<TerminalEvent>,
}

fn shell(script: &str) -> Program {
    Program {
        title: "test".to_owned(),
        shown: script.to_owned(),
        words: vec!["sh".into(), "-c".into(), script.into()],
        folder: env::temp_dir(),
        search: Vec::new(),
        is_shell: false,
    }
}

impl Running {
    fn start(program: &Program) -> Self {
        let starter = [env!("CARGO_BIN_EXE_knockon"), "--lead-terminal"].map(Into::into);
        let (sender, events) = mpsc::channel();
        let on_event = move |event| {
            let _ = sender.send(event);
        };
        Self {
            terminal: Terminal::start(&starter, program, SIZE, on_event).unwrap(),
            events,
        }
    }

    fn text(&self) -> String {
        let screen = self.terminal.look();
        let rows = (0..SIZE.rows).map(|row| screen.line(row));
        rows.collect::<Vec<_>>().join("\n").trim_end().to_owned()
    }

    fn wait_for(&self, text: &str) {
        wait_until(|| self.text().contains(text), || self.text());
    }

    fn exit(&self) -> Exit {
        loop {
            if let TerminalEvent::Ended(exit) = self.events.recv_timeout(WAIT).unwrap() {
                return exit;
            }
        }
    }
}

fn wait_until(is_done: impl Fn() -> bool, state: impl Fn() -> String) {
    let deadline = Instant::now() + WAIT;
    while !is_done() {
        assert!(Instant::now() < deadline, "never happened: {}", state());
        thread::sleep(Duration::from_millis(5));
    }
}

fn is_running(process: &str) -> bool {
    let stat = fs::read_to_string(Path::new("/proc").join(process).join("stat"));
    stat.is_ok_and(|stat| !stat.contains(") Z "))
}

/// A file that a program writes to, away from its terminal.
fn notes(name: &str) -> PathBuf {
    env::temp_dir().join(format!("knockon-{name}-{}", process::id()))
}

#[test]
fn a_program_gets_a_real_terminal_and_what_is_typed() {
    let script = "test -t 0 && test -t 1 && stty size; : < /dev/tty && echo own; read word; echo got $word; exit 3";
    let running = Running::start(&shell(script));
    running.wait_for("own");
    assert!(running.text().starts_with("10 60"), "{}", running.text());
    running.terminal.write(b"hello\n".to_vec());
    assert_eq!(running.exit(), Exit::Code(3));
    running.wait_for("got hello");
    assert_eq!(running.terminal.exit(), Some(Exit::Code(3)));
}

#[test]
fn a_program_hears_that_its_terminal_changed_size() {
    let script = "trap 'stty size' WINCH; echo ready; while :; do sleep 0.02; done";
    let running = Running::start(&shell(script));
    running.wait_for("ready");
    let size = Size {
        rows: 7,
        columns: 33,
    };
    running.terminal.resize(size);
    running.wait_for("7 33");
}

#[test]
fn control_c_reaches_the_program_and_not_knockon() {
    let running = Running::start(&shell("echo ready; sleep 60"));
    running.wait_for("ready");
    running.terminal.write(vec![3]);
    let exit = running.exit();
    assert!(
        matches!(exit, Exit::Signal(2) | Exit::Code(130)),
        "{exit:?}"
    );
}

#[test]
fn stopping_ends_everything_that_was_started() {
    let numbers = notes("numbers");
    // One child has a group of its own, and one ignores the polite signals.
    let script = format!(
        "set -m; sleep 61 & echo $! >> {0}; sh -c 'trap \"\" TERM HUP; echo $$ >> {0}; sleep 62' & echo ready; wait",
        numbers.display()
    );
    let running = Running::start(&shell(&script));
    running.wait_for("ready");
    let read = || fs::read_to_string(&numbers).unwrap_or_default();
    wait_until(|| read().lines().count() == 2, read);
    let started: Vec<_> = read().lines().map(str::to_owned).collect();
    assert!(started.iter().all(|process| is_running(process)));

    running.terminal.stop();
    assert!(!running.exit().is_success());
    assert!(!started.iter().any(|process| is_running(process)));
    fs::remove_file(numbers).unwrap();
}

#[test]
fn a_forgotten_terminal_leaves_nothing_behind() {
    let number = notes("forgotten");
    let script = format!("echo $$ > {}; echo ready; sleep 63", number.display());
    let running = Running::start(&shell(&script));
    running.wait_for("ready");
    let process = fs::read_to_string(&number).unwrap().trim().to_owned();
    assert!(is_running(&process));
    drop(running);
    wait_until(|| !is_running(&process), || process.clone());
    fs::remove_file(number).unwrap();
}

#[test]
fn a_missing_program_says_so_in_its_terminal() {
    let program = Program {
        words: vec!["no-such-program".into()],
        ..shell("")
    };
    let running = Running::start(&program);
    assert_eq!(running.exit(), Exit::Code(127));
    running.wait_for("Can't start no-such-program");
}

#[test]
fn a_flood_of_output_is_announced_once_until_someone_looks() {
    let running = Running::start(&shell("yes | head -c 1000000; echo done"));
    let is_printed = |event: &TerminalEvent| *event == TerminalEvent::Printed;
    let mut printed = 0;
    while running
        .events
        .recv_timeout(WAIT)
        .is_ok_and(|event| is_printed(&event))
    {
        printed += 1;
    }
    printed += running.events.try_iter().filter(is_printed).count();
    assert_eq!(printed, 1);
    running.wait_for("done");
}
