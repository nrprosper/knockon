use std::io::{self, stdout};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::thread;
use std::time::{Duration, Instant};

use knockon_client::{Client, ClientEvent};
use ratatui::DefaultTerminal;
use ratatui::crossterm::event::{self, Event};
use ratatui::crossterm::execute;
use ratatui::crossterm::terminal::{BeginSynchronizedUpdate, EndSynchronizedUpdate};

use crate::app::App;
use crate::event::AppEvent;
use crate::view;

// Daemon messages can arrive in floods. Key presses skip this wait.
const DAEMON_REDRAW_EVERY: Duration = Duration::from_millis(33);

type OnClientEvent = Box<dyn Fn(ClientEvent) + Send>;

/// Runs the interface until the user quits. `connect` is called after the first frame.
pub fn run(project: String, connect: impl FnOnce(OnClientEvent) -> Client) -> io::Result<()> {
    let mut terminal = ratatui::try_init()?;
    let result = show(&mut terminal, project, connect);
    ratatui::try_restore()?;
    result
}

fn show(
    terminal: &mut DefaultTerminal,
    project: String,
    connect: impl FnOnce(OnClientEvent) -> Client,
) -> io::Result<()> {
    let mut app = App::new(project);
    draw(terminal, &app)?;

    let (sender, events) = mpsc::channel();
    let from_daemon = sender.clone();
    let _client = connect(Box::new(move |event| {
        let _ = from_daemon.send(AppEvent::Daemon(event));
    }));
    thread::spawn(move || read_input(&sender));

    let mut drawn = Instant::now();
    while !app.should_quit {
        if !update(&mut app, &events, drawn) {
            break;
        }
        draw(terminal, &app)?;
        drawn = Instant::now();
    }
    Ok(())
}

/// Applies events until it is time to redraw. Returns false when nothing can arrive any more.
fn update(app: &mut App, events: &Receiver<AppEvent>, drawn: Instant) -> bool {
    let Ok(mut event) = events.recv() else {
        return false;
    };
    loop {
        let from_user = event.is_from_user();
        app.handle(event);
        if from_user {
            return true;
        }
        let wait = DAEMON_REDRAW_EVERY.saturating_sub(drawn.elapsed());
        event = match events.recv_timeout(wait) {
            Ok(next) if !wait.is_zero() => next,
            Ok(next) => {
                app.handle(next);
                return true;
            }
            Err(RecvTimeoutError::Timeout | RecvTimeoutError::Disconnected) => return true,
        };
    }
}

fn draw(terminal: &mut DefaultTerminal, app: &App) -> io::Result<()> {
    execute!(stdout(), BeginSynchronizedUpdate)?;
    terminal.draw(|frame| view::draw(frame, app))?;
    execute!(stdout(), EndSynchronizedUpdate)
}

fn read_input(sender: &Sender<AppEvent>) {
    loop {
        let event = match event::read() {
            Ok(Event::Key(key)) => AppEvent::Key(key),
            Ok(Event::Resize(..)) => AppEvent::Resize,
            Ok(_) => continue,
            Err(_) => AppEvent::InputClosed,
        };
        let closed = matches!(event, AppEvent::InputClosed);
        if sender.send(event).is_err() || closed {
            return;
        }
    }
}
