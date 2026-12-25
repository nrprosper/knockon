//! A program in a terminal of its own.

mod process;
mod pty;
mod screen;

use std::ffi::OsString;
use std::fs::File;
use std::io::{self, Read, Write};
use std::process::{Child, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::Instant;

use crate::Program;
use process::Process;

pub use process::Exit;
pub use pty::become_leader;
pub use screen::{Cell, Color, Screen, Scroll};

const READ_AT_ONCE: usize = 64 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Size {
    pub rows: u16,
    pub columns: u16,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TerminalEvent {
    /// Something was printed. Not said again before someone has looked.
    Printed,
    Ended(Exit),
}

/// Runs a program until it ends or is stopped. Everything slow happens on other threads.
pub struct Terminal {
    screen: Arc<SharedScreen>,
    /// Nothing for a terminal without a program.
    running: Option<Running>,
    typed: Sender<Vec<u8>>,
}

struct Running {
    process: Arc<Process>,
    controller: File,
}

struct SharedScreen {
    screen: Mutex<Screen>,
    is_news_told: AtomicBool,
    /// Someone waits to look at it, and goes first.
    is_wanted: AtomicBool,
}

impl Terminal {
    /// `starter` has to call `become_leader` with the words that follow its own.
    pub fn start(
        starter: &[OsString],
        program: &Program,
        size: Size,
        on_event: impl Fn(TerminalEvent) + Send + Sync + 'static,
    ) -> io::Result<Self> {
        let (controller, theirs) = pty::open_pair(size)?;
        let mut command = program.command(starter);
        command
            .stdin(Stdio::from(theirs.try_clone()?))
            .stdout(Stdio::from(theirs.try_clone()?))
            .stderr(Stdio::from(theirs));
        let child = command.spawn()?;
        // It would keep the other end of the terminal open.
        drop(command);

        let controller = File::from(controller);
        let (reader, writer) = (controller.try_clone()?, controller.try_clone()?);
        let process = Arc::new(Process::new(&child));
        let screen = Arc::new(SharedScreen::new(size));
        let on_event = Arc::new(on_event);
        let (typed, to_write) = mpsc::channel();
        thread::spawn(move || write_all(writer, &to_write));
        {
            let (process, on_event) = (Arc::clone(&process), Arc::clone(&on_event));
            thread::spawn(move || watch(&process, child, on_event.as_ref()));
        }
        {
            let (screen, replies) = (Arc::clone(&screen), typed.clone());
            thread::spawn(move || read_all(reader, &screen, &replies, on_event.as_ref()));
        }
        Ok(Self {
            screen,
            running: Some(Running {
                process,
                controller,
            }),
            typed,
        })
    }

    /// A terminal that runs nothing, and what is typed into it. For tests of what shows it.
    pub fn without_program(size: Size) -> (Self, Receiver<Vec<u8>>) {
        let (typed, received) = mpsc::channel();
        let terminal = Self {
            screen: Arc::new(SharedScreen::new(size)),
            running: None,
            typed,
        };
        (terminal, received)
    }

    /// What is on screen right now.
    pub fn look(&self) -> MutexGuard<'_, Screen> {
        // First, so that nothing printed from now on is missed.
        self.screen.is_news_told.store(false, Ordering::SeqCst);
        self.screen.is_wanted.store(true, Ordering::SeqCst);
        let screen = self.screen.lock();
        self.screen.is_wanted.store(false, Ordering::SeqCst);
        screen
    }

    pub fn write(&self, bytes: Vec<u8>) {
        let _ = self.typed.send(bytes);
    }

    pub fn resize(&self, size: Size) {
        let mut screen = self.screen.lock();
        if screen.size() == size {
            return;
        }
        screen.resize(size);
        if let Some(running) = &self.running {
            let _ = pty::set_size(&running.controller, size);
        }
    }

    pub fn stop(&self) {
        if let Some(running) = &self.running {
            running.process.stop();
        }
    }

    pub fn exit(&self) -> Option<Exit> {
        self.running.as_ref()?.process.exit()
    }

    /// Whether the program ended before the deadline.
    pub fn has_ended_by(&self, deadline: Instant) -> bool {
        let running = self.running.as_ref();
        running.is_none_or(|running| running.process.has_ended_by(deadline))
    }
}

// A forgotten terminal must not leave a server behind.
impl Drop for Terminal {
    fn drop(&mut self) {
        self.stop();
    }
}

impl std::fmt::Debug for Terminal {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.debug_struct("Terminal").finish_non_exhaustive()
    }
}

impl SharedScreen {
    fn new(size: Size) -> Self {
        Self {
            screen: Mutex::new(Screen::new(size)),
            is_news_told: AtomicBool::new(false),
            is_wanted: AtomicBool::new(false),
        }
    }

    fn lock(&self) -> MutexGuard<'_, Screen> {
        self.screen.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

fn read_all(
    mut controller: File,
    screen: &SharedScreen,
    replies: &Sender<Vec<u8>>,
    on_event: &impl Fn(TerminalEvent),
) {
    let mut buffer = vec![0; READ_AT_ONCE];
    loop {
        let read = match controller.read(&mut buffer) {
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            // Every program that had this terminal is gone.
            Ok(0) | Err(_) => return,
            Ok(read) => read,
        };
        // Otherwise a program that never stops printing could take every turn.
        while screen.is_wanted.load(Ordering::SeqCst) {
            thread::yield_now();
        }
        let reply = {
            let mut screen = screen.lock();
            screen.print(&buffer[..read]);
            screen.take_replies()
        };
        if !reply.is_empty() {
            let _ = replies.send(reply);
        }
        if !screen.is_news_told.swap(true, Ordering::SeqCst) {
            on_event(TerminalEvent::Printed);
        }
    }
}

fn write_all(mut controller: File, typed: &Receiver<Vec<u8>>) {
    for bytes in typed {
        if controller.write_all(&bytes).is_err() {
            return;
        }
    }
}

fn watch(process: &Process, mut child: Child, on_event: &impl Fn(TerminalEvent)) {
    on_event(TerminalEvent::Ended(process.wait(&mut child)));
}
