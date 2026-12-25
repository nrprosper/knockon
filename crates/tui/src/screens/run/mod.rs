//! Scripts, tests and shells, each in a terminal of its own.

mod draw;
mod rows;
mod session;

use std::path::{Path, PathBuf};
use std::time::Instant;

use knockon_protocol::Location;
use knockon_run::{Exit, Package, Program, Scroll, Size, Terminal};
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

use self::rows::Row;
use self::session::{Session, State};
use super::Focus;
use crate::effect::Effect;
use crate::keys::{bytes_of, bytes_of_paste};
use crate::widgets::{Input, List, Step};

const FIRST_SIZE: Size = Size {
    rows: 24,
    columns: 80,
};

#[derive(Debug)]
pub struct Run {
    pub focus: Focus,
    /// Every key goes to the program.
    is_in_program: bool,
    packages: Vec<Package>,
    is_loaded: bool,
    failure: Option<String>,
    filter: Input,
    is_filtering: bool,
    sessions: Vec<Session>,
    last_id: u64,
    /// The session that is shown while a script is selected.
    current: Option<u64>,
    rows: Vec<Row>,
    list: List,
    /// How much room the last terminal had.
    size: Size,
}

impl Default for Run {
    fn default() -> Self {
        Self {
            focus: Focus::List,
            is_in_program: false,
            packages: Vec::new(),
            is_loaded: false,
            failure: None,
            filter: Input::default(),
            is_filtering: false,
            sessions: Vec::new(),
            last_id: 0,
            current: None,
            rows: Vec::new(),
            list: List::default(),
            size: FIRST_SIZE,
        }
    }
}

impl Run {
    pub fn update(&mut self, packages: Result<Vec<Package>, String>) {
        match packages {
            Ok(packages) => {
                self.is_loaded = true;
                self.failure = None;
                if self.packages != packages {
                    self.packages = packages;
                    self.arrange();
                }
            }
            Err(reason) => self.failure = Some(reason),
        }
    }

    /// How many programs run, for the number beside the screen's name.
    pub fn count(&self) -> usize {
        self.running().count()
    }

    pub fn running(&self) -> impl Iterator<Item = &Session> {
        self.sessions.iter().filter(|session| session.is_running())
    }

    pub fn titles_of_running(&self) -> Vec<String> {
        let running = self.running();
        running
            .map(|session| session.program.title.clone())
            .collect()
    }

    /// Whether letters are text for the filter, and not keys.
    pub fn is_filtering(&self) -> bool {
        self.is_filtering
    }

    pub fn is_in_program(&self) -> bool {
        self.is_in_program
    }

    /// Adds a session and shows it. A program that already runs isn't started twice.
    pub fn start(&mut self, program: Program, now: i64) -> Vec<Effect> {
        let mut sessions = self.sessions.iter();
        let same = sessions.position(|session| session.program == program);
        let is_shell = program.is_shell;
        let index = match same.filter(|_| !is_shell) {
            Some(index) if self.sessions[index].is_running() => {
                self.show(index);
                return Vec::new();
            }
            Some(index) => {
                let is_kept = self.sessions[index].is_kept;
                self.last_id += 1;
                self.sessions[index] = Session::new(self.last_id, program, now);
                self.sessions[index].is_kept = is_kept;
                index
            }
            None => {
                self.last_id += 1;
                let session = Session::new(self.last_id, program, now);
                self.sessions.push(session);
                self.sessions.len() - 1
            }
        };
        self.is_in_program = is_shell;
        self.show(index);
        let session = &self.sessions[index];
        vec![Effect::Start {
            id: session.id,
            program: Box::new(session.program.clone()),
            size: self.size,
        }]
    }

    pub fn show_started(&mut self, id: u64, terminal: Result<Terminal, String>) {
        let Some(session) = self.session_mut(id) else {
            return;
        };
        match terminal {
            Ok(terminal) => session.attach(terminal),
            Err(reason) => {
                session.state = State::Failed(reason);
                self.is_in_program = false;
            }
        }
    }

    pub fn show_printed(&mut self, id: u64) {
        if let Some(session) = self.session_mut(id) {
            session.forget_place();
        }
    }

    /// Returns what to say about it to someone who looks at another screen.
    pub fn show_ended(
        &mut self,
        id: u64,
        exit: Exit,
        now: i64,
    ) -> (Vec<Effect>, Option<Result<String, String>>) {
        let Some(session) = self.session_mut(id) else {
            return (Vec::new(), None);
        };
        session.state = State::Ended(exit, now - session.started);
        let title = session.program.title.clone();
        if session.runs_again {
            let program = session.program.clone();
            return (self.start(program, now), None);
        }
        let news = match exit {
            _ if session.is_asked_to_stop => None,
            exit if exit.is_success() => Some(Ok(format!("{title} ended well"))),
            Exit::Code(code) => Some(Err(format!("{title} failed with exit code {code}"))),
            Exit::Signal(signal) => Some(Err(format!("{title} was ended by signal {signal}"))),
        };
        (Vec::new(), news)
    }

    /// Stops everything, and says whether it ended in time.
    pub fn stop_all(&mut self, deadline: Instant) -> bool {
        for session in &mut self.sessions {
            session.stop();
        }
        let mut terminals = self.sessions.iter().filter_map(|it| it.terminal.as_ref());
        terminals.all(|terminal| terminal.has_ended_by(deadline))
    }

    #[cfg(test)]
    pub fn terminal(&self, id: u64) -> &Terminal {
        let mut sessions = self.sessions.iter();
        let session = sessions.find(|session| session.id == id).unwrap();
        session.terminal.as_ref().unwrap()
    }

    fn session_mut(&mut self, id: u64) -> Option<&mut Session> {
        self.sessions.iter_mut().find(|session| session.id == id)
    }

    fn show(&mut self, index: usize) {
        self.current = Some(self.sessions[index].id);
        self.is_filtering = false;
        self.arrange();
        let row = self.rows.iter().position(|row| *row == Row::Session(index));
        self.list.jump(row.unwrap_or(0));
    }

    fn arrange(&mut self) {
        self.rows = rows::arrange(&self.sessions, &self.packages, &self.filter.text());
        self.list.clamp(self.rows.len());
        self.leave_titles(false);
    }

    fn arrange_from_top(&mut self) {
        self.list = List::default();
        self.arrange();
        // The filter is about scripts, so the first of them is what people mean.
        let first = self
            .rows
            .iter()
            .position(|row| matches!(row, Row::Script(..)));
        if let Some(first) = first.filter(|_| !self.filter.text().is_empty()) {
            self.list.selected = first;
        }
    }

    fn leave_titles(&mut self, is_going_up: bool) {
        let rows = &self.rows;
        let is_title = |index: usize| rows[index].is_title();
        self.list.leave_titles(rows.len(), is_going_up, is_title);
    }

    fn selected(&self) -> Option<Row> {
        self.rows.get(self.list.selected).copied()
    }

    /// The session that the keys are about.
    fn current(&self) -> Option<usize> {
        let id = self.current?;
        self.sessions.iter().position(|session| session.id == id)
    }

    pub fn type_key(&mut self, key: &KeyEvent) {
        let is_control = key.modifiers.contains(KeyModifiers::CONTROL);
        let is_leaving = key.code == KeyCode::Char('g') && is_control;
        let session = self.current().map(|index| &mut self.sessions[index]);
        // After its end, the key that comes next must not turn into a command.
        match session.filter(|session| session.is_running() && !is_leaving) {
            Some(session) => session.type_bytes(|application, _| bytes_of(key, application)),
            None => self.is_in_program = false,
        }
    }

    pub fn paste(&mut self, text: &str) {
        if self.is_in_program {
            if let Some(index) = self.current() {
                self.sessions[index].type_bytes(|_, marked| bytes_of_paste(text, marked));
            }
        } else if self.is_filtering {
            self.filter.insert(text);
            self.arrange_from_top();
        }
    }

    /// Returns `None` when the user wants to go back.
    pub fn press(&mut self, key: &KeyEvent, root: &Path) -> Option<Vec<Effect>> {
        if self.is_filtering {
            self.press_in_filter(key);
            return Some(Vec::new());
        }
        let session = match (self.focus, self.selected()) {
            (Focus::List, Some(Row::Session(index))) => Some(index),
            (Focus::List, _) => None,
            (Focus::Detail, _) => self.current(),
        };
        match (key.code, session) {
            (KeyCode::Tab | KeyCode::BackTab, _) => {
                self.focus = match self.focus {
                    Focus::List if self.current().is_some() => Focus::Detail,
                    _ => Focus::List,
                };
            }
            (KeyCode::Char('t'), _) => {
                let folder = root.join(self.folder());
                return Some(vec![Effect::Run(vec![Program::shell(&folder)])]);
            }
            (KeyCode::Char('/'), _) => {
                self.focus = Focus::List;
                self.is_filtering = true;
            }
            (KeyCode::Esc, _) if self.focus == Focus::Detail => self.focus = Focus::List,
            (KeyCode::Esc, _) if !self.filter.text().is_empty() => {
                self.filter = Input::default();
                self.arrange();
            }
            (KeyCode::Esc, _) => return None,
            (KeyCode::Enter, None) => return Some(self.start_selected(root)),
            (KeyCode::Char('x'), Some(index)) => self.stop_or_remove(index),
            (KeyCode::Char('R'), Some(index)) => return Some(self.run_again(index)),
            (KeyCode::Char('v'), Some(index)) => {
                self.sessions[index].is_kept = !self.sessions[index].is_kept;
            }
            (KeyCode::Char('n'), Some(index)) => self.sessions[index].find(root, true),
            (KeyCode::Char('p'), Some(index)) => self.sessions[index].find(root, false),
            (KeyCode::Char('e'), Some(index)) => {
                let place = self.sessions[index].place().into_iter();
                let edit = place.map(|(file, line, _)| Effect::Edit { file, line });
                return Some(edit.collect());
            }
            (KeyCode::Enter, Some(index)) => {
                let session = &self.sessions[index];
                if let Some((file, line, column)) = session.place() {
                    let place = Location { file, line, column };
                    return Some(vec![Effect::Open(place)]);
                }
                self.current = Some(session.id);
                if session.is_running() {
                    self.is_in_program = true;
                } else {
                    self.focus = Focus::Detail;
                }
            }
            _ => self.step(key, session),
        }
        Some(Vec::new())
    }

    fn step(&mut self, key: &KeyEvent, session: Option<usize>) {
        let Some(step) = Step::from_key(key) else {
            return;
        };
        if let (Focus::Detail, Some(index)) = (self.focus, session) {
            let half = usize::from(self.size.rows / 2).max(1);
            return self.sessions[index].scroll(match step {
                Step::Up => Scroll::Up(1),
                Step::Down => Scroll::Down(1),
                Step::PageUp => Scroll::Up(half),
                Step::PageDown => Scroll::Down(half),
                Step::Top => Scroll::Top,
                Step::Bottom => Scroll::Bottom,
            });
        }
        let before = self.list.selected;
        self.list.step(step, self.rows.len());
        self.leave_titles(self.list.selected < before);
        if let Some(Row::Session(index)) = self.selected() {
            self.current = Some(self.sessions[index].id);
        }
    }

    /// Where a new shell opens: the package of the selected script.
    fn folder(&self) -> PathBuf {
        match self.selected() {
            Some(Row::Script(package, _) | Row::Broken(package)) => {
                self.packages[package].folder.clone()
            }
            _ => PathBuf::new(),
        }
    }

    fn start_selected(&self, root: &Path) -> Vec<Effect> {
        match self.selected() {
            Some(Row::Script(package, script)) => {
                let package = &self.packages[package];
                let program = package.program(root, &package.scripts[script]);
                vec![Effect::Run(vec![program])]
            }
            _ => Vec::new(),
        }
    }

    fn stop_or_remove(&mut self, index: usize) {
        if self.sessions[index].is_running() {
            return self.sessions[index].stop();
        }
        self.sessions.remove(index);
        self.focus = Focus::List;
        self.arrange();
        self.current = match self.selected() {
            Some(Row::Session(index)) => Some(self.sessions[index].id),
            _ => None,
        };
    }

    // The same program can't always run twice, as with two servers on one port.
    fn run_again(&mut self, index: usize) -> Vec<Effect> {
        let session = &mut self.sessions[index];
        if session.is_running() {
            session.runs_again = true;
            session.stop();
            return Vec::new();
        }
        vec![Effect::Run(vec![session.program.clone()])]
    }

    fn press_in_filter(&mut self, key: &KeyEvent) {
        match key.code {
            KeyCode::Enter | KeyCode::Tab => self.is_filtering = false,
            KeyCode::Esc => {
                self.is_filtering = false;
                self.filter = Input::default();
                self.arrange_from_top();
            }
            KeyCode::Up | KeyCode::Down => self.step(key, None),
            _ => {
                let before = self.filter.text();
                self.filter.press(key);
                if self.filter.text() != before {
                    self.arrange_from_top();
                }
            }
        }
    }

    pub fn hints(&self) -> Vec<(&'static str, &'static str)> {
        if self.is_in_program {
            let current = self.current().map(|index| &self.sessions[index]);
            return if current.is_some_and(Session::is_running) {
                vec![("ctrl+g", "leave the terminal, every other key goes to it")]
            } else {
                vec![("any key", "back to the list")]
            };
        }
        if self.is_filtering {
            return vec![("enter", "keep"), ("esc", "show all")];
        }
        let session = match (self.focus, self.selected()) {
            (Focus::List, Some(Row::Session(index))) => Some(index),
            (Focus::List, _) => None,
            (Focus::Detail, _) => self.current(),
        };
        let Some(session) = session.map(|index| &self.sessions[index]) else {
            let mut hints = vec![("t", "terminal"), ("/", "filter")];
            if matches!(self.selected(), Some(Row::Script(..))) {
                hints.insert(0, ("enter", "run"));
            }
            if self.current.is_some() {
                hints.push(("tab", "output"));
            }
            return hints;
        };
        let mut hints = if session.place().is_some() {
            vec![("enter", "open code"), ("e", "edit"), ("n", "next place")]
        } else if session.is_running() {
            vec![("enter", "type"), ("x", "stop"), ("n", "place in code")]
        } else {
            vec![("n", "place in code"), ("R", "run again"), ("x", "remove")]
        };
        hints.push(match self.focus {
            Focus::List => ("tab", "output"),
            Focus::Detail => ("tab", "list"),
        });
        hints.push(match session.is_kept {
            true => ("v", "don't keep on screen"),
            false => ("v", "keep on screen"),
        });
        hints.push(("t", "terminal"));
        hints
    }
}
