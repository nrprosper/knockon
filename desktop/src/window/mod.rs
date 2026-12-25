mod changes;
mod conversation;
mod desk;
mod findings;
mod pane;
mod side;
mod task;

use gpui_kit::{App, KeyBinding, actions};

pub use desk::Desk;

actions!(knockon, [Quit, NextMode, StopAgent, ShowAgent, ShowYours]);

pub fn init(cx: &mut App) {
    gpui_kit::init(cx);
    crate::theme::init(cx);
    #[cfg(feature = "measure")]
    crate::measure::init(cx);
    cx.bind_keys([
        KeyBinding::new("ctrl-q", Quit, Some("Desk")),
        KeyBinding::new("shift-tab", NextMode, Some("Desk")),
        KeyBinding::new("escape", StopAgent, Some("Desk")),
        KeyBinding::new("ctrl-1", ShowAgent, Some("Desk")),
        KeyBinding::new("ctrl-2", ShowYours, Some("Desk")),
    ]);
}
