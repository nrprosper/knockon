use std::mem;
use std::path::PathBuf;

use knockon_client::ClientEvent;
use knockon_git::{GitError, Head};
use knockon_protocol::{IndexState, ServerMessage};
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyEventKind, KeyModifiers};

use crate::dialogs::{Answer, Dialog};
use crate::effect::Effect;
use crate::event::AppEvent;
use crate::git::{Action, Finished, Loaded, Look};
use crate::screens::{BlamePage, Branches, Changes, History};
use crate::widgets::Input;

#[derive(Debug, PartialEq, Eq)]
pub enum Connection {
    Connecting,
    Connected,
    Lost { reason: String },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tab {
    Changes,
    History,
    Branches,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Message {
    Done(String),
    Problem(String),
}

#[derive(Debug)]
pub struct App {
    pub project: String,
    pub connection: Connection,
    pub index: IndexState,
    pub head: Option<Head>,
    pub tab: Tab,
    pub changes: Changes,
    pub history: History,
    pub branches: Branches,
    pub blame: Option<BlamePage>,
    pub dialog: Option<Dialog>,
    pub message: Option<Message>,
    pub now: i64,
    clock: fn() -> i64,
    pub should_quit: bool,
    wanted_blame: Option<(PathBuf, Option<String>)>,
    /// The message of a commit that was refused, so it isn't typed twice.
    draft: Input,
}

impl App {
    pub fn new(project: String, clock: fn() -> i64) -> Self {
        Self {
            project,
            connection: Connection::Connecting,
            index: IndexState::Starting,
            head: None,
            tab: Tab::Changes,
            changes: Changes::default(),
            history: History::default(),
            branches: Branches::default(),
            blame: None,
            dialog: None,
            message: None,
            now: clock(),
            clock,
            should_quit: false,
            wanted_blame: None,
            draft: Input::default(),
        }
    }

    /// Updates the state and says what has to be done next.
    pub fn handle(&mut self, event: AppEvent) -> Vec<Effect> {
        let effects = match event {
            AppEvent::Key(key) if key.kind != KeyEventKind::Release => self.press(&key),
            AppEvent::Paste(text) => {
                if let Some(dialog) = &mut self.dialog {
                    dialog.paste(&text);
                }
                Vec::new()
            }
            AppEvent::Key(_) | AppEvent::Resize => Vec::new(),
            AppEvent::Focused => self.refresh(),
            AppEvent::InputClosed => {
                self.should_quit = true;
                Vec::new()
            }
            AppEvent::Daemon(event) => self.hear(event),
            AppEvent::Loaded(loaded) => self.show(*loaded),
            AppEvent::Finished(finished) => self.finish(finished),
        };
        for effect in &effects {
            if let Effect::Look(Look::Blame(file, commit)) = effect {
                self.wanted_blame = Some((file.clone(), commit.clone()));
            }
        }
        effects
    }

    /// Reads again what is on screen. Lists keep their place.
    pub fn refresh(&self) -> Vec<Effect> {
        let mut looks = vec![Look::Status];
        match self.tab {
            Tab::Changes => {}
            Tab::History => looks.push(Look::Log { skip: 0 }),
            Tab::Branches => looks.push(Look::Branches),
        }
        looks.into_iter().map(Effect::Look).collect()
    }

    fn press(&mut self, key: &KeyEvent) -> Vec<Effect> {
        self.message = None;
        let is_control = key.modifiers.contains(KeyModifiers::CONTROL);
        if is_control && key.code == KeyCode::Char('c') {
            self.should_quit = true;
            return Vec::new();
        }
        if let Some(dialog) = &mut self.dialog {
            match dialog.press(key) {
                Answer::Stay => {}
                Answer::Close => self.dialog = None,
                Answer::Do(effect) => {
                    self.dialog = None;
                    return vec![effect];
                }
            }
            return Vec::new();
        }
        match key.code {
            KeyCode::Char('q') => self.should_quit = true,
            KeyCode::Char('?') => self.dialog = Some(Dialog::Help),
            KeyCode::Char('r') => return self.refresh(),
            KeyCode::Char('1') => return self.open(Tab::Changes),
            KeyCode::Char('2') => return self.open(Tab::History),
            KeyCode::Char('3') => return self.open(Tab::Branches),
            _ => return self.press_on_screen(key),
        }
        Vec::new()
    }

    fn press_on_screen(&mut self, key: &KeyEvent) -> Vec<Effect> {
        if let Some(page) = &mut self.blame {
            return page.press(key).unwrap_or_else(|| {
                self.blame = None;
                Vec::new()
            });
        }
        match (self.tab, key.code) {
            (Tab::Changes, KeyCode::Char('c')) => self.start_commit(),
            (Tab::Changes, KeyCode::Char('C')) => match self.changes.staged_count() {
                0 => self.start_commit(),
                _ => return vec![Effect::CommitInEditor(String::new())],
            },
            (Tab::Changes, _) => return self.changes.press(key),
            (Tab::History, _) => return self.history.press(key),
            (Tab::Branches, KeyCode::Char('N')) => {
                self.dialog = Some(Dialog::NewBranch(Input::default()));
            }
            (Tab::Branches, _) => return self.branches.press(key),
        }
        Vec::new()
    }

    fn open(&mut self, tab: Tab) -> Vec<Effect> {
        self.tab = tab;
        self.blame = None;
        self.wanted_blame = None;
        self.refresh()
    }

    fn start_commit(&mut self) {
        let files = self.changes.staged_count();
        if files == 0 {
            let text = "Nothing is staged. Press space on a file first.";
            self.message = Some(Message::Problem(text.to_owned()));
            return;
        }
        let message = mem::take(&mut self.draft);
        self.dialog = Some(Dialog::Commit { message, files });
    }

    fn hear(&mut self, event: ClientEvent) -> Vec<Effect> {
        match event {
            ClientEvent::Connected { .. } => self.connection = Connection::Connected,
            ClientEvent::Disconnected { reason } => self.connection = Connection::Lost { reason },
            ClientEvent::Message(ServerMessage::Index { state }) => self.index = state,
            ClientEvent::Message(ServerMessage::WorkspaceChanged) => return self.refresh(),
            ClientEvent::Message(_) => {}
        }
        Vec::new()
    }

    fn show(&mut self, loaded: Loaded) -> Vec<Effect> {
        match loaded {
            Loaded::Status(status) => {
                self.now = (self.clock)();
                if let Ok(status) = &status {
                    self.head = Some(status.head.clone());
                }
                return self.changes.update(status);
            }
            Loaded::Diff(change, side, diff) => self.changes.show(&change, side, diff),
            Loaded::Log(skip, Ok(page)) => return self.history.update(skip, page),
            Loaded::BranchLog(name, Ok(commits)) => self.branches.show(&name, commits),
            Loaded::Commit(hash, detail) => match &mut self.blame {
                Some(page) if page.shows_commit() => page.show(&hash, detail, self.now),
                _ => self.history.show(&hash, detail, self.now),
            },
            Loaded::Branches(branches) => return self.branches.update(branches),
            Loaded::Blame(file, commit, blame) => {
                if self.wanted_blame != Some((file.clone(), commit)) {
                    return Vec::new();
                }
                self.wanted_blame = None;
                match blame {
                    Ok(blame) => self.blame = Some(BlamePage::new(file, blame)),
                    Err(error) => self.report("Can't show who changed this file", &error),
                }
            }
            Loaded::Log(_, Err(error)) | Loaded::BranchLog(_, Err(error)) => {
                self.report("Can't read the history", &error);
            }
        }
        Vec::new()
    }

    fn finish(&mut self, finished: Finished) -> Vec<Effect> {
        match finished {
            Finished::Staged => {}
            Finished::Committed(hash) => {
                self.message = Some(Message::Done(format!("Committed {hash}")));
            }
            Finished::Previewed(branch, changes) => {
                self.dialog = Some(Dialog::Switch { branch, changes });
                return Vec::new();
            }
            Finished::Switched(name) => {
                self.message = Some(Message::Done(format!("Now on {name}")));
            }
            Finished::Failed(action, error) => {
                self.changes.retry();
                if let Action::Commit(message) = &action {
                    self.draft = Input::new(message);
                }
                self.report(title_of(&action), &error);
            }
        }
        self.refresh()
    }

    // One line fits in the footer. A hook's output needs more room.
    fn report(&mut self, title: &'static str, error: &GitError) {
        let reason = error.to_string();
        if reason.lines().count() > 1 {
            self.dialog = Some(Dialog::Problem { title, reason });
        } else {
            self.message = Some(Message::Problem(format!("{title}: {reason}")));
        }
    }
}

fn title_of(action: &Action) -> &'static str {
    match action {
        Action::Stage(_) | Action::StageHunk(..) => "Not staged",
        Action::Unstage(_) | Action::UnstageHunk(..) => "Not unstaged",
        Action::Commit(_) => "Not committed",
        Action::PreviewSwitch(_) | Action::Switch(_) => "Not switched",
        Action::CreateBranch(_) => "Branch not created",
    }
}
