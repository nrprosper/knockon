use std::ffi::OsString;
use std::io::{self, stdout};
use std::path::Path;
use std::process::{self, Command, Stdio};
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::thread;
use std::time::{Duration, Instant};

use knockon_client::{Client, ClientEvent};
use knockon_git::Repository;
use knockon_run::{Editor, Program, Size, Terminal, TerminalEvent, missing_editor};
use ratatui::DefaultTerminal;
use ratatui::crossterm::event::{
    DisableBracketedPaste, DisableFocusChange, EnableBracketedPaste, EnableFocusChange,
};
use ratatui::crossterm::execute;
use ratatui::crossterm::terminal::{BeginSynchronizedUpdate, EndSynchronizedUpdate};

use crate::app::{App, Message};
use crate::effect::Effect;
use crate::event::{AppEvent, ProgramEvent};
use crate::input::{Keyboard, is_terminal_gone};
use crate::jobs::Jobs;
use crate::theme::Theme;
use crate::{text, view};

/// How long programs may take to stop when knockon quits.
const STOP_WITHIN: Duration = Duration::from_secs(3);

type OnClientEvent = Box<dyn Fn(ClientEvent) + Send>;

/// Runs the interface until the user quits. `connect` is called after the first frame.
/// Programs are run by `starter`, which has to give each of them its own terminal.
pub fn run(
    root: &Path,
    starter: Vec<OsString>,
    connect: impl FnOnce(OnClientEvent) -> Client,
) -> io::Result<()> {
    let mut terminal = open_terminal()?;
    let result = show(&mut terminal, root, starter, connect);
    // There is nothing left to restore then, and libraries crash when they try.
    if is_terminal_gone() {
        process::exit(1);
    }
    close_terminal()?;
    result
}

fn open_terminal() -> io::Result<DefaultTerminal> {
    let terminal = ratatui::try_init()?;
    execute!(stdout(), EnableFocusChange, EnableBracketedPaste)?;
    Ok(terminal)
}

fn close_terminal() -> io::Result<()> {
    execute!(stdout(), DisableBracketedPaste, DisableFocusChange)?;
    ratatui::try_restore()
}

struct Runner<'a> {
    terminal: &'a mut DefaultTerminal,
    app: App,
    theme: Theme,
    repository: Repository,
    jobs: Jobs,
    keyboard: Arc<Keyboard>,
    client: Option<Client>,
    starter: Vec<OsString>,
    events: Sender<AppEvent>,
}

fn show(
    terminal: &mut DefaultTerminal,
    root: &Path,
    starter: Vec<OsString>,
    connect: impl FnOnce(OnClientEvent) -> Client,
) -> io::Result<()> {
    let mut app = App::new(root.to_owned(), text::now);
    let theme = Theme::from_environment();
    draw(terminal, &mut app, &theme)?;

    let (sender, events) = mpsc::channel();
    let repository = Repository::new(root.to_owned());
    let mut runner = Runner {
        terminal,
        app,
        theme,
        jobs: Jobs::start(&repository, &sender),
        repository,
        keyboard: Keyboard::start(sender.clone()),
        client: None,
        starter,
        events: sender.clone(),
    };
    let first = runner.app.refresh();
    runner.perform(first)?;
    runner.client = Some(connect(Box::new(move |event| {
        let _ = sender.send(AppEvent::Daemon(event));
    })));
    let result = runner.run(&events);
    // Nothing that was started here outlives knockon.
    runner.app.run.stop_all(Instant::now() + STOP_WITHIN);
    result
}

impl Runner<'_> {
    fn run(&mut self, events: &Receiver<AppEvent>) -> io::Result<()> {
        let mut drawn = Instant::now();
        while !self.app.should_quit {
            if !self.update(events, drawn)? {
                break;
            }
            draw(self.terminal, &mut self.app, &self.theme)?;
            drawn = Instant::now();
        }
        Ok(())
    }

    /// Applies events until it is time to redraw. Returns false when nothing can arrive any more.
    fn update(&mut self, events: &Receiver<AppEvent>, drawn: Instant) -> io::Result<bool> {
        let Ok(mut event) = events.recv() else {
            return Ok(false);
        };
        loop {
            let patience = event.patience();
            let effects = self.app.handle(event);
            self.perform(effects)?;
            let wait = patience.saturating_sub(drawn.elapsed());
            if wait.is_zero() {
                return Ok(true);
            }
            event = match events.recv_timeout(wait) {
                Ok(next) => next,
                Err(RecvTimeoutError::Timeout | RecvTimeoutError::Disconnected) => {
                    return Ok(true);
                }
            };
        }
    }

    fn perform(&mut self, effects: Vec<Effect>) -> io::Result<()> {
        for effect in effects {
            match effect {
                Effect::Look(look) => self.jobs.look(look),
                Effect::Act(action) => self.jobs.act(action),
                Effect::Send(message) => {
                    if let Some(client) = &self.client {
                        client.send(message);
                    }
                }
                Effect::Edit { file, line } => self.edit(&file, line)?,
                Effect::Start { id, program, size } => self.start(id, *program, size),
                Effect::CommitInEditor(message) => {
                    let mut commit = self.repository.interactive();
                    commit.args(["commit", "--edit", "--message", &message]);
                    if message.trim().is_empty() {
                        commit = self.repository.interactive();
                        commit.arg("commit");
                    }
                    self.lend_terminal(commit, true)?;
                }
                // The app has already carried these out.
                Effect::Ask(..)
                | Effect::Drop(_)
                | Effect::Find { .. }
                | Effect::Open(_)
                | Effect::OpenOutline(_)
                | Effect::AskTrust(_)
                | Effect::AskName(..)
                | Effect::AskPath(_)
                | Effect::Preview(..)
                | Effect::Run(_)
                | Effect::TrustAndRun(_)
                | Effect::Test { .. }
                | Effect::Quit => {}
            }
        }
        Ok(())
    }

    // On another thread, because a slow disk can hold up the start of a program.
    fn start(&self, id: u64, program: Program, size: Size) {
        let (starter, events) = (self.starter.clone(), self.events.clone());
        thread::spawn(move || {
            let hears = events.clone();
            let on_event = move |event| {
                let event = match event {
                    TerminalEvent::Printed => ProgramEvent::Printed,
                    TerminalEvent::Ended(exit) => ProgramEvent::Ended(exit),
                };
                let _ = hears.send(AppEvent::Program(id, event));
            };
            let terminal = Terminal::start(&starter, &program, size, on_event);
            let terminal = terminal.map_err(|error| error.to_string());
            let _ = events.send(AppEvent::Program(id, ProgramEvent::Started(terminal)));
        });
    }

    fn edit(&mut self, file: &Path, line: u32) -> io::Result<()> {
        let path = self.repository.root().join(file);
        if !path.is_file() {
            let text = format!("{} isn't on disk any more", file.display());
            self.app.message = Some(Message::Problem(text));
            return Ok(());
        }
        let Some(editor) = Editor::for_terminal() else {
            self.app.message = Some(Message::Problem(missing_editor().to_string()));
            return Ok(());
        };
        let mut command = editor.command(&path, line);
        command.current_dir(self.repository.root());
        if editor.needs_terminal() {
            return self.lend_terminal(command, false);
        }
        let text = format!("Opening {} in {}", file.display(), editor.name());
        self.app.message = Some(Message::Done(text));
        self.open_alongside(command);
        Ok(())
    }

    fn open_alongside(&mut self, mut command: Command) {
        command.stdin(Stdio::null());
        command.stdout(Stdio::null()).stderr(Stdio::null());
        match command.spawn() {
            // Waiting for it keeps a closed editor from staying behind as a zombie.
            Ok(mut child) => drop(thread::spawn(move || child.wait())),
            Err(error) => self.app.message = Some(problem(&command, &error)),
        }
    }

    /// Gives the whole terminal to another program until it exits.
    fn lend_terminal(&mut self, mut command: Command, explains_failure: bool) -> io::Result<()> {
        close_terminal()?;
        let result = self.keyboard.lend(|| {
            let status = command.status()?;
            // A hook's reason would vanish with the program's output.
            if explains_failure && !status.success() {
                println!("\nPress enter to go back to knockon.");
                io::stdin().read_line(&mut String::new())?;
            }
            Ok(())
        });
        *self.terminal = open_terminal()?;
        if let Err(error) = result {
            self.app.message = Some(problem(&command, &error));
        }
        let effects = self.app.refresh();
        for effect in effects {
            if let Effect::Look(look) = effect {
                self.jobs.look(look);
            }
        }
        Ok(())
    }
}

fn problem(command: &Command, error: &io::Error) -> Message {
    let program = command.get_program().display();
    Message::Problem(format!("Can't start {program}: {error}"))
}

fn draw(terminal: &mut DefaultTerminal, app: &mut App, theme: &Theme) -> io::Result<()> {
    execute!(stdout(), BeginSynchronizedUpdate)?;
    terminal.draw(|frame| view::draw(frame, app, theme))?;
    execute!(stdout(), EndSynchronizedUpdate)
}
