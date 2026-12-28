mod changes;
mod conversation;
mod desk;
mod edit;
mod findings;
mod frame;
mod pane;
mod project;
mod side;
mod task;
mod tasks;

use gpui_kit::{App, KeyBinding, actions};

pub use desk::Desk;

actions!(
    knockon,
    [
        Quit,
        NextMode,
        NewTask,
        NextTask,
        PreviousTask,
        StopAgent,
        ShowAgent,
        ShowYours,
        ToggleClaude,
        ToggleFindings,
        EditFile,
        SaveFile,
        LeaveFile,
        OpenOutside
    ]
);

pub fn init(cx: &mut App) {
    gpui_kit::init(cx);
    crate::theme::init(cx);
    #[cfg(feature = "measure")]
    crate::measure::init(cx);
    cx.bind_keys([
        KeyBinding::new("ctrl-q", Quit, Some("Desk")),
        KeyBinding::new("shift-tab", NextMode, Some("Desk")),
        KeyBinding::new("ctrl-n", NewTask, Some("Desk")),
        KeyBinding::new("ctrl-tab", NextTask, Some("Desk")),
        KeyBinding::new("ctrl-shift-tab", PreviousTask, Some("Desk")),
        KeyBinding::new("escape", StopAgent, Some("Desk")),
        KeyBinding::new("alt-1", ToggleClaude, Some("Desk")),
        KeyBinding::new("alt-2", ToggleFindings, Some("Desk")),
        KeyBinding::new("f4", EditFile, Some("Desk")),
        KeyBinding::new("shift-f4", OpenOutside, Some("Desk")),
        KeyBinding::new("ctrl-s", SaveFile, Some("OpenFile")),
        KeyBinding::new("escape", LeaveFile, Some("OpenFile")),
        KeyBinding::new("ctrl-1", ShowAgent, Some("Desk")),
        KeyBinding::new("ctrl-2", ShowYours, Some("Desk")),
    ]);
}
