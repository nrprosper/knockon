use knockon_client::ClientEvent;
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
}

impl AppEvent {
    /// Only the daemon can flood the interface. Everything else is drawn at once.
    pub fn is_urgent(&self) -> bool {
        !matches!(self, Self::Daemon(_))
    }
}
