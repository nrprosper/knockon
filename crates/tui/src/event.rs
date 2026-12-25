use knockon_client::ClientEvent;
use ratatui::crossterm::event::KeyEvent;

#[derive(Debug)]
pub enum AppEvent {
    Key(KeyEvent),
    Resize,
    Daemon(ClientEvent),
    InputClosed,
}

impl AppEvent {
    pub fn is_from_user(&self) -> bool {
        !matches!(self, Self::Daemon(_))
    }
}
