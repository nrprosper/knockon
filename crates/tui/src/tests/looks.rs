use knockon_client::ClientEvent;
use knockon_protocol::{IndexState, PROTOCOL_VERSION, ServerMessage};
use ratatui::style::Modifier;

use super::user::User;
use crate::app::App;
use crate::event::AppEvent;
use crate::theme;

fn connected() -> AppEvent {
    AppEvent::Daemon(ClientEvent::Connected {
        root: "/work/shop".into(),
        pid: 1,
        version: PROTOCOL_VERSION,
    })
}

fn index(state: IndexState) -> AppEvent {
    AppEvent::Daemon(ClientEvent::Message(ServerMessage::Index { state }))
}

#[test]
fn first_frame_needs_no_daemon_and_no_git() {
    let mut user = User::new();
    insta::assert_snapshot!(user.screen(100, 6));
}

#[test]
fn changes_with_the_diff_beside_them() {
    let mut user = User::with_changes();
    user.send(connected());
    user.send(index(IndexState::Indexing { done: 3, total: 12 }));
    user.press("j j tab n");
    insta::assert_snapshot!(user.screen(110, 24));
}

#[test]
fn history_with_the_selected_commit() {
    let mut user = User::with_changes();
    user.press("2 j");
    insta::assert_snapshot!(user.screen(110, 16));
}

#[test]
fn branches_and_the_switch_preview() {
    let mut user = User::with_changes();
    user.press("3 j enter");
    insta::assert_snapshot!(user.screen(110, 16));
}

#[test]
fn blame_names_each_author_once() {
    let mut user = User::with_changes();
    user.press("j j b");
    insta::assert_snapshot!(user.screen(80, 12));
}

#[test]
fn help_lists_the_keys() {
    let mut user = User::with_changes();
    user.press("?");
    insta::assert_snapshot!(user.screen(90, 26));
}

#[test]
fn a_narrow_terminal_shows_one_half_at_a_time() {
    let mut user = User::with_changes();
    user.press("j j");
    assert!(user.screen(60, 20).contains("New files"));
    user.press("tab");
    let screen = user.screen(60, 20);
    assert!(screen.contains("line 1") && !screen.contains("New files"));
}

#[test]
fn survives_every_size() {
    let mut user = User::with_changes();
    for keys in [
        "j j", "tab", "?", "esc", "c", "esc", "tab b", "esc 2", "tab", "3", "enter",
    ] {
        user.press(keys);
        for (width, height) in [(1, 1), (2, 3), (5, 2), (10, 4), (79, 5), (80, 1), (300, 90)] {
            user.screen(width, height);
        }
    }
}

#[test]
fn control_codes_in_a_file_never_reach_the_terminal() {
    let mut user = User::new();
    user.write("evil.ts", "\x1b]0;owned\x07\x1b[2J\n");
    user.refresh();
    let buffer = user.buffer(100, 10);
    let is_safe = |symbol: &str| !symbol.chars().any(char::is_control);
    assert!(buffer.content().iter().all(|cell| is_safe(cell.symbol())));
}

#[test]
fn colour_fills_changed_lines_to_the_edge() {
    let mut user = User::with_changes();
    user.press("j j tab");
    let buffer = user.buffer(110, 24);
    let added = theme::for_tests().added_line.bg.unwrap();
    let row = (0..24).find(|row| buffer[(45, *row)].bg == added).unwrap();
    assert_eq!(buffer[(109, row)].bg, added);
}

#[test]
fn nothing_is_boxed_or_reversed() {
    let mut user = User::with_changes();
    user.press("c");
    let buffer = user.buffer(110, 24);
    for cell in buffer.content() {
        assert!(!"┌┐└┘╭╮╰╯│─║═".contains(cell.symbol()) || cell.symbol() == " ");
        assert!(!cell.modifier.contains(Modifier::REVERSED));
    }
}

#[test]
fn a_lost_daemon_is_shown_and_git_still_works() {
    let mut user = User::with_changes();
    let reason = "gone".to_owned();
    user.send(connected());
    user.send(AppEvent::Daemon(ClientEvent::Disconnected { reason }));
    user.press("j j space");
    assert!(user.screen(110, 24).contains("disconnected: gone"));
    assert!(
        user.git(&["diff", "--cached", "--name-only"])
            .contains("users.ts")
    );
}

#[test]
fn a_folder_without_git_says_so() {
    let mut app = User::new();
    std::fs::remove_dir_all(app.root.join(".git")).unwrap();
    // The temporary folder itself must not be inside a repository.
    app.app = App::new("/work/plain".into(), || 0);
    app.refresh();
    assert!(app.screen(110, 6).contains("not a git repository"));
}

#[test]
fn narrow_terminals_name_only_the_open_tab() {
    let mut user = User::with_changes();
    let header = |user: &mut User| user.screen(80, 10).lines().next().unwrap().to_owned();
    let changes = header(&mut user);
    assert!(
        changes.contains("1 Changes 3  2  3  4  5  6 ") && changes.contains("main"),
        "{changes}"
    );
    user.press("6");
    let nest = header(&mut user);
    assert!(nest.contains(" 1 3  2  3  4  5  6 Nest "), "{nest}");
}
