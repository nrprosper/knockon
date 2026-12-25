use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;
use std::{io, thread};

use ratatui::crossterm::event::{self, Event};
use rustix::event::{PollFd, PollFlags, poll};
use rustix::io::Errno;
use rustix::stdio::stdin;
use rustix::termios::{isatty, tcgetattr};

use crate::event::AppEvent;

const CHECK_PAUSE_EVERY: Duration = Duration::from_millis(100);

/// Reads the keyboard on its own thread. It can be paused, so an editor gets every key.
#[derive(Default)]
pub struct Keyboard {
    is_paused: AtomicBool,
    reading: Mutex<()>,
}

impl Keyboard {
    pub fn start(events: Sender<AppEvent>) -> Arc<Self> {
        let keyboard = Arc::new(Self::default());
        let reader = Arc::clone(&keyboard);
        let on_hangup = events.clone();
        thread::spawn(move || watch_for_hangup(&on_hangup));
        thread::spawn(move || reader.read(&events));
        keyboard
    }

    /// Runs something that needs the keyboard for itself.
    pub fn lend<T>(&self, work: impl FnOnce() -> T) -> T {
        self.is_paused.store(true, Ordering::SeqCst);
        let reading = self.lock();
        let result = work();
        self.is_paused.store(false, Ordering::SeqCst);
        drop(reading);
        result
    }

    fn lock(&self) -> MutexGuard<'_, ()> {
        self.reading.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn read(&self, events: &Sender<AppEvent>) {
        loop {
            if self.is_paused.load(Ordering::SeqCst) {
                thread::sleep(Duration::from_millis(5));
                continue;
            }
            let event = {
                let _reading = self.lock();
                next_event()
            };
            let event = match event {
                Ok(None) => continue,
                Ok(Some(event)) => event,
                Err(_) => AppEvent::InputClosed,
            };
            let is_closed = matches!(event, AppEvent::InputClosed);
            if events.send(event).is_err() || is_closed {
                return;
            }
        }
    }
}

fn next_event() -> io::Result<Option<AppEvent>> {
    if !event::poll(CHECK_PAUSE_EVERY)? {
        return Ok(None);
    }
    Ok(match event::read()? {
        Event::Key(key) => Some(AppEvent::Key(key)),
        Event::Paste(text) => Some(AppEvent::Paste(text)),
        Event::Resize(..) => Some(AppEvent::Resize),
        Event::FocusGained => Some(AppEvent::Focused),
        Event::FocusLost | Event::Mouse(_) => None,
    })
}

// Reading from a closed terminal spins forever inside the input library, so this notices it.
fn watch_for_hangup(events: &Sender<AppEvent>) {
    let input = stdin();
    if !isatty(input) {
        return;
    }
    let mut asked = [PollFd::new(&input, PollFlags::empty())];
    while let Err(Errno::INTR) = poll(&mut asked, None) {}
    let _ = events.send(AppEvent::InputClosed);
}

/// A terminal that hung up answers every question with an input/output error.
pub fn is_terminal_gone() -> bool {
    matches!(tcgetattr(stdin()), Err(Errno::IO))
}
