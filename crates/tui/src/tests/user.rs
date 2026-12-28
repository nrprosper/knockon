use std::path::PathBuf;
use std::process::Command;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::mpsc::Receiver;
use std::{env, fs, process};

use knockon_client::ClientEvent;
use knockon_git::Repository;
use knockon_protocol::{IndexState, PROTOCOL_VERSION, ServerMessage};
use knockon_run::{Exit, Program, Terminal};
use ratatui::Terminal as Drawn;
use ratatui::backend::TestBackend;
use ratatui::buffer::Buffer;
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

use super::daemon::{Daemon, problem};
use crate::app::App;
use crate::effect::Effect;
use crate::event::{AppEvent, ProgramEvent};
use crate::work::{Finished, Loaded};
use crate::{theme, view};

const NOW: i64 = 1_767_400_000;

/// Someone using knockon in a small project of their own.
pub struct User {
    pub app: App,
    pub root: PathBuf,
    /// What the runner would have opened: an editor or a commit message.
    pub opened: Vec<Effect>,
    pub daemon: Daemon,
    /// Programs that would run now, with what was typed into them.
    pub started: Vec<(u64, Program, Receiver<Vec<u8>>)>,
    repository: Repository,
}

impl User {
    pub fn new() -> Self {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let number = NEXT.fetch_add(1, Ordering::Relaxed);
        let root = env::temp_dir().join(format!("knockon-tui-{}-{number}", process::id()));
        fs::create_dir_all(&root).unwrap();
        let mut user = Self {
            app: App::new(root.clone(), || NOW),
            repository: Repository::new(root.clone()),
            root,
            opened: Vec::new(),
            daemon: Daemon::default(),
            started: Vec::new(),
        };
        user.app.project = "shop".to_owned();
        user.git(&["init", "--quiet", "--initial-branch=main"]);
        for (key, value) in [
            ("user.name", "Ada Lovelace"),
            ("user.email", "ada@example.com"),
            ("commit.gpgSign", "false"),
            ("core.hooksPath", ".git/hooks"),
        ] {
            user.git(&["config", key, value]);
        }
        user
    }

    /// Two commits, then an edit in two places, a staged file and a new one.
    pub fn with_changes() -> Self {
        let mut user = Self::new();
        let lines: Vec<_> = (1..=30).map(|line| format!("line {line}")).collect();
        let users = lines.join("\n") + "\n";
        user.write("src/users.ts", &users);
        user.write("src/orders.ts", "export const orders = [];\n");
        user.commit("feat: users and orders");
        user.git(&["branch", "feature/audit"]);
        user.write("README.md", "Shop\n");
        user.commit("docs: add a readme");

        let edited = users.replace("line 3\n", "first\n");
        user.write(
            "src/users.ts",
            &edited.replace("line 28\n", "second\nmore\n"),
        );
        user.write("src/orders.ts", "export const orders = [1];\n");
        user.git(&["add", "src/orders.ts"]);
        user.write("src/new.ts", "export {};\n");
        user.refresh();
        user
    }

    /// Two small services. An edit in one of them calls something that doesn't exist.
    pub fn with_code() -> Self {
        let mut user = Self::new();
        let users =
            "export class Users {\n  find(id: number): User {\n    return this.all[id];\n  }\n}\n";
        let orders = "export class Orders {\n  constructor(private users: Users) {}\n  place(id: number) {\n    return id;\n  }\n}\n";
        user.write("src/users.ts", users);
        user.write("src/orders.ts", orders);
        user.commit("feat: users and orders");
        user.write(
            "src/orders.ts",
            &orders.replace("return id", "return this.users.find(id).mail"),
        );
        let file = user.root.join("src/orders.ts");
        let message = "Property 'mail' does not exist on type 'User'.\n  Did you mean 'email'?";
        user.daemon.problems = vec![problem(file, 4, (32, 36), message)];
        user.daemon.confirmed.clone_from(&user.daemon.problems);
        user.refresh();
        user.send(AppEvent::Daemon(ClientEvent::Connected {
            root: user.root.clone(),
            pid: 1,
            version: PROTOCOL_VERSION,
        }));
        user.become_ready();
        user
    }

    pub fn become_ready(&mut self) {
        let (files, millis) = (2, 5);
        let state = IndexState::Ready { files, millis };
        let ready = ClientEvent::Message(ServerMessage::Index { state });
        self.send(AppEvent::Daemon(ready));
    }

    pub fn git(&self, arguments: &[&str]) -> String {
        let output = Command::new("git")
            .arg("-C")
            .arg(&self.root)
            .args(arguments)
            .env("GIT_AUTHOR_DATE", "2026-01-01T00:00:00Z")
            .env("GIT_COMMITTER_DATE", "2026-01-01T00:00:00Z")
            .output()
            .unwrap();
        let complaints = String::from_utf8_lossy(&output.stderr);
        assert!(output.status.success(), "git {arguments:?}: {complaints}");
        String::from_utf8_lossy(&output.stdout).into_owned()
    }

    pub fn write(&self, name: &str, content: &str) {
        let file = self.root.join(name);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, content).unwrap();
    }

    pub fn read(&self, name: &str) -> String {
        fs::read_to_string(self.root.join(name)).unwrap()
    }

    pub fn commit(&self, message: &str) {
        self.git(&["add", "--all"]);
        self.git(&["commit", "--quiet", "--message", message]);
    }

    pub fn refresh(&mut self) {
        let effects = self.app.refresh();
        self.perform(effects);
    }

    pub fn send(&mut self, event: AppEvent) {
        let effects = self.app.handle(event);
        self.perform(effects);
    }

    /// Presses keys separated by spaces: letters, or names such as `tab`.
    pub fn press(&mut self, keys: &str) {
        for key in keys.split(' ') {
            self.send(AppEvent::Key(key_event(key)));
        }
    }

    pub fn type_text(&mut self, text: &str) {
        for letter in text.chars() {
            self.send(AppEvent::Key(KeyEvent::from(KeyCode::Char(letter))));
        }
    }

    /// Lets the program that was started last print something.
    pub fn print(&mut self, text: &str) {
        let id = self.started.last().unwrap().0;
        let screen = self.app.run.terminal(id);
        screen.look().print(text.replace('\n', "\r\n").as_bytes());
        self.send(AppEvent::Program(id, ProgramEvent::Printed));
    }

    pub fn end(&mut self, code: i32) {
        let id = self.started.last().unwrap().0;
        self.send(AppEvent::Program(id, ProgramEvent::Ended(Exit::Code(code))));
    }

    /// What was typed into the program that was started last.
    pub fn typed(&self) -> String {
        let bytes: Vec<_> = self
            .started
            .last()
            .unwrap()
            .2
            .try_iter()
            .flatten()
            .collect();
        String::from_utf8(bytes).unwrap()
    }

    pub fn screen(&mut self, width: u16, height: u16) -> String {
        self.draw(width, height).backend().to_string()
    }

    pub fn buffer(&mut self, width: u16, height: u16) -> Buffer {
        self.draw(width, height).backend().buffer().clone()
    }

    fn draw(&mut self, width: u16, height: u16) -> Drawn<TestBackend> {
        let mut terminal = Drawn::new(TestBackend::new(width, height)).unwrap();
        let theme = theme::for_tests();
        terminal
            .draw(|frame| view::draw(frame, &mut self.app, &theme))
            .unwrap();
        terminal
    }

    // The runner does the same on background threads.
    fn perform(&mut self, effects: Vec<Effect>) {
        for effect in effects {
            let event = match effect {
                Effect::Look(look) => {
                    AppEvent::Loaded(Box::new(Loaded::from(&self.repository, look)))
                }
                Effect::Act(action) => AppEvent::Finished(Finished::from(&self.repository, action)),
                Effect::Send(message) => {
                    for answer in self.daemon.answer(&self.root, message) {
                        self.send(AppEvent::Daemon(ClientEvent::Message(answer)));
                    }
                    continue;
                }
                Effect::Start { id, program, size } => {
                    let (terminal, typed) = Terminal::without_program(size);
                    self.started.push((id, *program, typed));
                    AppEvent::Program(id, ProgramEvent::Started(Ok(terminal)))
                }
                other => {
                    self.opened.push(other);
                    continue;
                }
            };
            self.send(event);
        }
    }
}

impl Drop for User {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

fn key_event(name: &str) -> KeyEvent {
    let code = match name {
        "tab" => KeyCode::Tab,
        "enter" => KeyCode::Enter,
        "esc" => KeyCode::Esc,
        "backspace" => KeyCode::Backspace,
        "space" => KeyCode::Char(' '),
        "ctrl+g" => return KeyEvent::new(KeyCode::Char('g'), KeyModifiers::CONTROL),
        "ctrl+c" => return KeyEvent::new(KeyCode::Char('c'), KeyModifiers::CONTROL),
        "ctrl+o" => return KeyEvent::new(KeyCode::Char('o'), KeyModifiers::CONTROL),
        "alt+x" => return KeyEvent::new(KeyCode::Char('x'), KeyModifiers::ALT),
        letter => KeyCode::Char(letter.chars().next().unwrap()),
    };
    KeyEvent::from(code)
}
