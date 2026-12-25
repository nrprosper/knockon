use knockon_client::ClientEvent;
use knockon_protocol::{IndexState, ServerMessage};
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyEventKind, KeyModifiers};

use crate::event::AppEvent;

#[derive(Debug, PartialEq, Eq)]
pub enum Connection {
    Connecting,
    Connected,
    Lost { reason: String },
}

#[derive(Debug)]
pub struct App {
    pub project: String,
    pub connection: Connection,
    pub index: IndexState,
    pub shows_help: bool,
    pub should_quit: bool,
}

impl App {
    pub fn new(project: String) -> Self {
        Self {
            project,
            connection: Connection::Connecting,
            index: IndexState::Starting,
            shows_help: false,
            should_quit: false,
        }
    }

    pub fn handle(&mut self, event: AppEvent) {
        match event {
            AppEvent::Key(key) if key.kind != KeyEventKind::Release => self.press(key),
            AppEvent::Key(_) | AppEvent::Resize => {}
            AppEvent::InputClosed => self.should_quit = true,
            AppEvent::Daemon(event) => self.hear(event),
        }
    }

    fn press(&mut self, key: KeyEvent) {
        match (key.code, key.modifiers) {
            (KeyCode::Char('c'), KeyModifiers::CONTROL) | (KeyCode::Char('q'), _) => {
                self.should_quit = true;
            }
            (KeyCode::Char('?'), _) => self.shows_help = !self.shows_help,
            (KeyCode::Esc, _) => self.shows_help = false,
            _ => {}
        }
    }

    fn hear(&mut self, event: ClientEvent) {
        match event {
            ClientEvent::Connected { .. } => self.connection = Connection::Connected,
            ClientEvent::Disconnected { reason } => self.connection = Connection::Lost { reason },
            ClientEvent::Message(ServerMessage::Index { state }) => self.index = state,
            ClientEvent::Message(_) => {}
        }
    }
}
