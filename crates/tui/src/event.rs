use std::time::Duration;

use knockon_client::ClientEvent;
use knockon_run::{Exit, Terminal};
use ratatui::crossterm::event::KeyEvent;

use crate::work::{Finished, Loaded};

#[derive(Debug)]
pub enum AppEvent {
    Key(KeyEvent),
    Paste(String),
    Resize,
    /// The user came back to this terminal, perhaps from their editor.
    Focused,
    InputClosed,
    Daemon(ClientEvent),
    Loaded(Box<Loaded>),
    Finished(Finished),
    /// About a program that was started with this number.
    Program(u64, ProgramEvent),
}

#[derive(Debug)]
pub enum ProgramEvent {
    Started(Result<Terminal, String>),
    Printed,
    Ended(Exit),
}

impl AppEvent {
    /// How long it can wait to be drawn together with what follows. Only the daemon and
    /// programs can flood the interface.
    pub fn patience(&self) -> Duration {
        match self {
            Self::Daemon(_) => Duration::from_millis(33),
            // Someone may be typing, and wait for their letters.
            Self::Program(_, ProgramEvent::Printed) => Duration::from_millis(8),
            _ => Duration::ZERO,
        }
    }
}
