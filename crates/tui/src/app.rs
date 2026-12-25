use std::collections::HashSet;
use std::mem;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use knockon_client::ClientEvent;
use knockon_git::{GitError, Head, Status};
use knockon_protocol::{
    ClientMessage, ImpactScope, IndexState, Location, PROTOCOL_VERSION, Query, ServerMessage,
};
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyEventKind, KeyModifiers};

use crate::code::{Source, is_code};
use crate::dialogs::{Answer, Check, Dialog};
use crate::effect::Effect;
use crate::event::AppEvent;
use crate::help;
use crate::lookup::Lookup;
use crate::questions::{Questions, Topic};
use crate::screens::{
    BlamePage, Branches, Changes, CodePage, Finder, History, Impact, Nest, PlacesPage, PreviewPage,
    Problems, Run, SignaturePage,
};
use crate::widgets::Input;
use crate::work::{Action, Files, Finished, Loaded, Look};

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
    Problems,
    Impact,
    Nest,
    Run,
}

/// Something opened on top of a screen. Escape goes back to what was there before.
#[derive(Debug)]
pub enum Page {
    Blame(BlamePage),
    Code(CodePage),
    Places(PlacesPage),
    Preview(Box<PreviewPage>),
    Signature(SignaturePage),
    /// The Run screen, on top of what a test was started from.
    Run,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Message {
    Done(String),
    Problem(String),
}

#[derive(Debug)]
pub struct App {
    pub root: PathBuf,
    pub project: String,
    pub connection: Connection,
    pub index: IndexState,
    pub head: Option<Head>,
    pub tab: Tab,
    pub changes: Changes,
    pub history: History,
    pub branches: Branches,
    pub problems: Problems,
    pub impact: Impact,
    pub nest: Nest,
    pub run: Run,
    /// Whether this project's code may run, once that is known.
    pub is_trusted: Option<bool>,
    /// The place in a test file whose test should run.
    pub wanted_test: Option<(PathBuf, u32)>,
    pub pages: Vec<Page>,
    pub finder: Option<Finder>,
    pub dialog: Option<Dialog>,
    pub message: Option<Message>,
    pub now: i64,
    clock: fn() -> i64,
    pub should_quit: bool,
    wanted_blame: Option<(PathBuf, Option<String>)>,
    /// The message of a commit that was refused, so it isn't typed twice.
    draft: Input,
    pub questions: Questions,
    pub lookup: Option<Lookup>,
    files: Arc<Files>,
    /// Another window keeps a daemon running that is too old for searching code.
    is_daemon_old: bool,
}

impl App {
    pub fn new(root: PathBuf, clock: fn() -> i64) -> Self {
        let name = root.file_name().unwrap_or(root.as_os_str());
        let project = name.to_string_lossy().into_owned();
        Self {
            root,
            project,
            connection: Connection::Connecting,
            index: IndexState::Starting,
            head: None,
            tab: Tab::Changes,
            changes: Changes::default(),
            history: History::default(),
            branches: Branches::default(),
            problems: Problems::default(),
            impact: Impact::default(),
            nest: Nest::default(),
            run: Run::default(),
            is_trusted: None,
            wanted_test: None,
            pages: Vec::new(),
            finder: None,
            dialog: None,
            message: None,
            now: clock(),
            clock,
            should_quit: false,
            wanted_blame: None,
            draft: Input::default(),
            questions: Questions::default(),
            lookup: None,
            files: Arc::default(),
            is_daemon_old: false,
        }
    }

    /// Updates the state and says what has to be done next.
    pub fn handle(&mut self, event: AppEvent) -> Vec<Effect> {
        let effects = match event {
            AppEvent::Key(key) if key.kind != KeyEventKind::Release => self.press(&key),
            AppEvent::Paste(text) => {
                match (&mut self.dialog, &mut self.finder) {
                    (Some(dialog), _) => dialog.paste(&text),
                    (None, Some(finder)) => {
                        let effects = finder.paste(&text);
                        return self.carry_out(effects);
                    }
                    (None, None) => self.paste(&text),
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
            AppEvent::Program(id, event) => self.hear_program(id, event),
        };
        let effects = self.carry_out(effects);
        for effect in &effects {
            if let Effect::Look(Look::Blame(file, commit)) = effect {
                self.wanted_blame = Some((file.clone(), commit.clone()));
            }
        }
        effects
    }

    // Some effects only change the app itself, and may lead to more effects.
    fn carry_out(&mut self, effects: Vec<Effect>) -> Vec<Effect> {
        let mut left = Vec::with_capacity(effects.len());
        for effect in effects {
            let more = match effect {
                Effect::Ask(topic, query) => {
                    if self.is_daemon_old {
                        self.explain_old_daemon(topic);
                        continue;
                    }
                    let messages = self.questions.ask(topic, query);
                    left.extend(messages.into_iter().map(Effect::Send));
                    continue;
                }
                Effect::Drop(topic) => {
                    let messages = self.questions.drop(topic);
                    left.extend(messages.into_iter().map(Effect::Send));
                    continue;
                }
                Effect::Find { name, place, query } => self.find(name, place, query),
                Effect::Open(place) => self.open_code(place),
                Effect::OpenOutline(file) => {
                    let files = Arc::clone(&self.files);
                    let (finder, effects) = Finder::outline(self.root.clone(), files, file);
                    self.finder = Some(finder);
                    effects
                }
                Effect::Preview(title, query) => self.preview(title, query),
                Effect::Run(programs) => self.run_programs(programs),
                Effect::TrustAndRun(programs) => self.trust_and_run(programs),
                Effect::Test { file, line } => self.test_file(file, line),
                Effect::Quit => {
                    self.should_quit = true;
                    continue;
                }
                Effect::AskName(name, place) => {
                    self.ask_name(name, place);
                    continue;
                }
                Effect::AskPath(file) => {
                    self.ask_path(&file);
                    continue;
                }
                Effect::AskTrust(version) => {
                    self.dialog = Some(Dialog::Trust(version));
                    continue;
                }
                other => {
                    left.push(other);
                    continue;
                }
            };
            left.extend(self.carry_out(more));
        }
        left
    }

    /// Reads again what is on screen. Lists keep their place.
    pub fn refresh(&mut self) -> Vec<Effect> {
        let mut looks = vec![Look::Status];
        match self.tab {
            Tab::Changes | Tab::Problems | Tab::Impact | Tab::Nest => {}
            Tab::History => looks.push(Look::Log { skip: 0 }),
            Tab::Branches => looks.push(Look::Branches),
            Tab::Run => looks.push(Look::Packages),
        }
        let mut effects: Vec<_> = looks.into_iter().map(Effect::Look).collect();
        match self.pages.last_mut() {
            Some(Page::Code(page)) => effects.extend(page.refresh()),
            Some(Page::Places(page)) => effects.extend(page.refresh()),
            Some(Page::Run) => effects.push(Effect::Look(Look::Packages)),
            Some(Page::Blame(_) | Page::Preview(_) | Page::Signature(_)) | None => {}
        }
        effects
    }

    pub fn time(&self) -> i64 {
        (self.clock)()
    }

    pub fn is_showing_problems(&self) -> bool {
        self.tab == Tab::Problems && self.pages.is_empty()
    }

    fn open_code(&mut self, mut place: Location) -> Vec<Effect> {
        place.file = self.root.join(&place.file);
        self.finder = None;
        let (page, effects) = CodePage::open(&place);
        self.pages.push(Page::Code(page));
        effects
    }

    fn open_finder(&mut self, for_files: bool) -> Vec<Effect> {
        let (root, files) = (self.root.clone(), Arc::clone(&self.files));
        let (finder, effects) = if for_files {
            Finder::files(root, files)
        } else {
            (Finder::symbols(root, files), Vec::new())
        };
        self.finder = Some(finder);
        effects
    }

    fn press(&mut self, key: &KeyEvent) -> Vec<Effect> {
        self.message = None;
        if self.is_in_program() {
            self.run.type_key(key);
            return Vec::new();
        }
        let is_control = key.modifiers.contains(KeyModifiers::CONTROL);
        if is_control && key.code == KeyCode::Char('c') {
            match &self.dialog {
                Some(Dialog::Quit(_)) => self.should_quit = true,
                _ => self.quit(),
            }
            return Vec::new();
        }
        if let Some(dialog) = &mut self.dialog {
            match dialog.press(key) {
                Answer::Stay => {}
                Answer::Close => {
                    self.dialog = None;
                    return vec![Effect::Drop(Topic::Commit)];
                }
                Answer::Do(effect) => {
                    self.dialog = None;
                    return vec![Effect::Drop(Topic::Commit), effect];
                }
            }
            return Vec::new();
        }
        if let Some(finder) = &mut self.finder {
            return finder.press(key).unwrap_or_else(|| {
                self.finder = None;
                vec![Effect::Drop(Topic::Symbols), Effect::Drop(Topic::Outline)]
            });
        }
        if self.is_typing() {
            return self.press_on_screen(key);
        }
        match key.code {
            KeyCode::Char('p') if is_control => return self.open_finder(true),
            KeyCode::Char('t') if is_control => return self.open_finder(false),
            _ if is_control => return self.press_on_screen(key),
            KeyCode::Char('f') => return self.open_finder(true),
            KeyCode::Char('s') => return self.open_finder(false),
            KeyCode::Char('q') => self.quit(),
            KeyCode::Char('?') => self.dialog = Some(Dialog::Help(help::keys_of(self))),
            KeyCode::Char('r') => return self.refresh(),
            KeyCode::Char('U') => return self.preview("Undo".to_owned(), Query::Undo),
            KeyCode::Char('1') => return self.open(Tab::Changes),
            KeyCode::Char('2') => return self.open(Tab::History),
            KeyCode::Char('3') => return self.open(Tab::Branches),
            KeyCode::Char('4') => return self.open(Tab::Problems),
            KeyCode::Char('5') => return self.open(Tab::Impact),
            KeyCode::Char('6') => return self.open(Tab::Nest),
            KeyCode::Char('7') => return self.open(Tab::Run),
            _ => return self.press_on_screen(key),
        }
        Vec::new()
    }

    fn explain_old_daemon(&mut self, topic: Topic) {
        let reason = DAEMON_IS_OLD.to_owned();
        match topic {
            Topic::Problems | Topic::Commit => {}
            Topic::Impact => self.impact.fail(reason),
            Topic::Nest => self.nest.fail(reason),
            Topic::Plan => {
                self.close_preview();
                self.message = Some(Message::Problem(reason));
            }
            _ => self.message = Some(Message::Problem(reason)),
        }
    }

    /// Whether letters are text here instead of keys.
    pub fn is_typing(&self) -> bool {
        match self.pages.last() {
            Some(Page::Signature(page)) => page.is_typing(),
            _ if self.is_showing_run() => self.run.is_filtering() || self.run.is_in_program(),
            Some(_) => false,
            None => self.tab == Tab::Nest && self.nest.is_typing(),
        }
    }

    fn paste(&mut self, text: &str) {
        if !self.is_typing() {
            return;
        }
        if self.is_showing_run() {
            return self.run.paste(text);
        }
        match self.pages.last_mut() {
            Some(Page::Signature(page)) => page.paste(text),
            _ => self.nest.paste(text),
        }
    }

    fn press_on_screen(&mut self, key: &KeyEvent) -> Vec<Effect> {
        if let Some(page) = self.pages.last_mut() {
            let effects = match page {
                Page::Blame(page) => page.press(key),
                Page::Code(page) => page.press(key, &self.root),
                Page::Places(page) => page.press(key),
                Page::Preview(page) => page.press(key),
                Page::Signature(page) => page.press(key),
                Page::Run => self.run.press(key, &self.root),
            };
            return effects.unwrap_or_else(|| {
                self.pages.pop();
                self.go_back()
            });
        }
        match (self.tab, key.code) {
            (Tab::Changes, KeyCode::Char('c')) => return self.start_commit(),
            (Tab::Changes, KeyCode::Char('C')) => match self.changes.staged_count() {
                0 => return self.start_commit(),
                _ => return vec![Effect::CommitInEditor(String::new())],
            },
            (Tab::Changes, _) => return self.changes.press(key),
            (Tab::History, _) => return self.history.press(key),
            (Tab::Branches, KeyCode::Char('N')) => {
                self.dialog = Some(Dialog::NewBranch(Input::default()));
            }
            (Tab::Branches, _) => return self.branches.press(key),
            (Tab::Problems, _) => return self.problems.press(key),
            (Tab::Impact, _) => return self.impact.press(key),
            (Tab::Nest, _) => return self.nest.press(key),
            (Tab::Run, _) => return self.run.press(key, &self.root).unwrap_or_default(),
        }
        Vec::new()
    }

    fn open(&mut self, tab: Tab) -> Vec<Effect> {
        self.tab = tab;
        self.pages.clear();
        self.wanted_blame = None;
        let topics = [
            Topic::Places,
            Topic::Definition,
            Topic::Signature,
            Topic::Plan,
        ];
        let mut effects = topics.map(Effect::Drop).to_vec();
        effects.extend(self.refresh());
        if tab == Tab::Problems {
            effects.extend(self.problems.open());
        }
        if tab == Tab::Nest {
            effects.extend(self.nest.update());
        }
        effects
    }

    // What lies below may have missed changes while it was covered.
    fn go_back(&mut self) -> Vec<Effect> {
        let topics = [
            Topic::Places,
            Topic::Describe,
            Topic::Signature,
            Topic::Plan,
        ];
        let mut effects = topics.map(Effect::Drop).to_vec();
        match self.pages.last_mut() {
            Some(Page::Code(page)) => effects.extend(page.refresh()),
            Some(Page::Places(page)) => effects.extend(page.refresh()),
            Some(Page::Blame(_) | Page::Preview(_) | Page::Signature(_) | Page::Run) => {}
            None if self.tab == Tab::Problems => effects.extend(self.problems.open()),
            None => {}
        }
        effects
    }

    fn start_commit(&mut self) -> Vec<Effect> {
        let files = self.changes.staged_count();
        if files == 0 {
            let text = "Nothing is staged. Press space on a file first.";
            self.message = Some(Message::Problem(text.to_owned()));
            return Vec::new();
        }
        let message = mem::take(&mut self.draft);
        let check = Check::default();
        self.dialog = Some(Dialog::Commit {
            message,
            files,
            check,
        });
        let scope = ImpactScope::Staged;
        vec![Effect::Ask(Topic::Commit, Query::Impact { scope })]
    }

    fn hear(&mut self, event: ClientEvent) -> Vec<Effect> {
        match event {
            ClientEvent::Connected { version, .. } => {
                self.connection = Connection::Connected;
                self.is_daemon_old = version.minor < PROTOCOL_VERSION.minor;
            }
            ClientEvent::Disconnected { reason } => {
                self.connection = Connection::Lost { reason };
                self.lose_write();
                self.wait_for_project();
                // Files can change while nobody watches.
                self.impact.expire();
                self.nest.expire();
            }
            ClientEvent::Message(ServerMessage::Index { state }) => {
                let is_ready = matches!(state, IndexState::Ready { .. });
                self.index = state;
                if !is_ready {
                    self.wait_for_project();
                }
                let mut effects = send(self.questions.set_ready(is_ready));
                if is_ready && self.is_trusted.is_none() && !self.is_daemon_old {
                    effects.extend(send(self.questions.ask(Topic::Allowed, Query::Trust)));
                }
                if is_ready && self.head.is_some() {
                    effects.extend(self.impact.update());
                }
                if is_ready && self.tab == Tab::Nest {
                    effects.extend(self.nest.update());
                }
                return effects;
            }
            ClientEvent::Message(ServerMessage::WorkspaceChanged) => {
                self.problems.expire();
                self.impact.expire();
                self.nest.expire();
                let mut effects = self.refresh();
                if self.tab == Tab::Nest {
                    effects.extend(self.nest.update());
                }
                return effects;
            }
            ClientEvent::Message(ServerMessage::Response { id, response }) => {
                if let Some(topic) = self.questions.settle(id, &response) {
                    return self.hear_answer(topic, response);
                }
            }
            ClientEvent::Message(_) => {}
        }
        Vec::new()
    }

    // Half an answer is worth nothing, because the question is asked again.
    fn wait_for_project(&mut self) {
        self.questions.set_ready(false);
        self.problems.restart();
        self.impact.restart();
        self.nest.restart();
        if let Some(Dialog::Commit { check, .. }) = &mut self.dialog {
            *check = Check::default();
        }
        for page in &mut self.pages {
            match page {
                Page::Places(places) => places.restart(),
                Page::Preview(preview) if !preview.is_writing() => {
                    // It is held until the project is loaded again.
                    if let Effect::Ask(topic, query) = preview.restart() {
                        self.questions.ask(topic, query);
                    }
                }
                _ => {}
            }
        }
    }

    fn show(&mut self, loaded: Loaded) -> Vec<Effect> {
        match loaded {
            Loaded::Status(status) => {
                self.now = (self.clock)();
                let mut effects = Vec::new();
                if let Ok(status) = &status {
                    self.head = Some(status.head.clone());
                    let changed = changed_files(&self.root, status);
                    effects.extend(self.problems.update_changed(changed));
                    effects.extend(self.impact.update());
                }
                effects.extend(self.changes.update(status));
                return effects;
            }
            Loaded::Diff(change, side, diff) => self.changes.show(&change, side, diff),
            Loaded::Log(skip, Ok(page)) => return self.history.update(skip, page),
            Loaded::BranchLog(name, Ok(commits)) => self.branches.show(&name, commits),
            Loaded::Commit(hash, detail) => match self.pages.last_mut() {
                Some(Page::Blame(page)) if page.shows_commit() => {
                    page.show(&hash, detail, self.now)
                }
                _ => self.history.show(&hash, detail, self.now),
            },
            Loaded::Branches(branches) => return self.branches.update(branches),
            Loaded::Blame(file, commit, blame) => {
                if self.wanted_blame != Some((file.clone(), commit)) {
                    return Vec::new();
                }
                self.wanted_blame = None;
                match blame {
                    Ok(blame) => self.pages.push(Page::Blame(BlamePage::new(file, blame))),
                    Err(error) => self.report("Can't show who changed this file", &error),
                }
            }
            Loaded::Files(Ok(files)) => {
                self.files = Arc::new(self.sort_files(files));
                if let Some(finder) = &mut self.finder {
                    return finder.update_files(Arc::clone(&self.files));
                }
            }
            Loaded::Files(Err(error)) => self.report("Can't list the files", &error),
            Loaded::Match(files, text, matches) => {
                if let Some(finder) = &mut self.finder {
                    return finder.show_matches(&files, &text, matches);
                }
            }
            Loaded::Lines(places, lines) => {
                if let Some(Page::Places(page)) = self.pages.last_mut() {
                    page.show_lines(lines);
                } else {
                    self.impact.show_lines(&places, lines);
                }
            }
            Loaded::Source(file, source) => return self.show_source(&file, source),
            Loaded::Packages(packages) => {
                self.run.update(packages.map_err(|error| error.to_string()));
            }
            Loaded::Tests(plan) => return self.show_test_plan(plan),
            Loaded::Log(_, Err(error)) | Loaded::BranchLog(_, Err(error)) => {
                self.report("Can't read the history", &error);
            }
        }
        Vec::new()
    }

    // Only one of these is on screen, and that one asked for the file.
    fn show_source(&mut self, file: &Path, source: Result<Source, String>) -> Vec<Effect> {
        let mut source = Some(source);
        if let Some(finder) = &mut self.finder {
            finder.show_source(file, &mut source);
        }
        if source.is_none() {
            return Vec::new();
        }
        match self.pages.last_mut() {
            Some(Page::Code(page)) => return page.show_source(file, &mut source),
            Some(Page::Places(page)) => page.show_source(file, &mut source),
            Some(Page::Blame(_) | Page::Preview(_) | Page::Signature(_) | Page::Run) => {}
            None => self.problems.show_source(file, &mut source),
        }
        Vec::new()
    }

    // Changed files come first, because they are what people work on.
    fn sort_files(&self, files: Files) -> Files {
        let changed: HashSet<_> = self.changes.paths().collect();
        let mut files: Vec<_> = files.paths.into_iter().zip(files.names).collect();
        files.sort_by_key(|(path, _)| !changed.contains(path.as_path()));
        let (paths, names) = files.into_iter().unzip();
        Files { paths, names }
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

const DAEMON_IS_OLD: &str =
    "Another window still runs an older knockon. Close it and start this one again.";

fn send(messages: Vec<ClientMessage>) -> Vec<Effect> {
    messages.into_iter().map(Effect::Send).collect()
}

fn changed_files(root: &Path, status: &Status) -> Vec<PathBuf> {
    let changes = status.changes.iter();
    let paths = changes.map(|change| root.join(&change.path));
    paths.filter(|path| is_code(path)).collect()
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
