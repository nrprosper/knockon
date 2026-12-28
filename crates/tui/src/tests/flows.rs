use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;

use knockon_client::ClientEvent;
use knockon_protocol::ServerMessage;

use super::user::User;
use crate::effect::Effect;
use crate::event::AppEvent;

fn staged(user: &User) -> String {
    user.git(&["diff", "--cached", "--name-only"])
}

#[test]
fn space_stages_and_moves_on_to_the_next_file() {
    let mut user = User::with_changes();
    user.press("j j space");
    assert_eq!(staged(&user), "src/orders.ts\nsrc/users.ts\n");
    user.press("space");
    assert_eq!(staged(&user), "src/new.ts\nsrc/orders.ts\nsrc/users.ts\n");
}

#[test]
fn space_on_a_heading_takes_the_whole_section() {
    let mut user = User::with_changes();
    user.press("g space");
    assert_eq!(staged(&user), "");
    user.press("a");
    assert_eq!(staged(&user), "src/new.ts\nsrc/orders.ts\nsrc/users.ts\n");
    user.press("u");
    assert_eq!(staged(&user), "");
}

#[test]
fn stages_only_the_change_under_the_cursor() {
    let mut user = User::with_changes();
    let before = user.read("src/users.ts");
    user.press("j j tab n space");

    let staged = user.git(&["diff", "--cached", "src/users.ts"]);
    assert!(staged.contains("+second") && !staged.contains("+first"));
    assert_eq!(user.read("src/users.ts"), before);
}

#[test]
fn a_second_press_waits_for_the_new_diff() {
    let mut user = User::with_changes();
    user.press("j j tab");
    // The first press is sent, but Git hasn't answered yet.
    let press = || AppEvent::Key(ratatui::crossterm::event::KeyCode::Char(' ').into());
    assert_eq!(user.app.handle(press()).len(), 1);
    assert_eq!(user.app.handle(press()), []);
}

#[test]
fn commits_what_is_staged() {
    let mut user = User::with_changes();
    user.press("c");
    user.type_text("feat: one order");
    user.press("alt+x enter");
    assert_eq!(user.git(&["log", "-1", "--format=%s"]), "feat: one order\n");
    assert!(user.screen(110, 24).contains("Committed "));
}

#[test]
fn an_empty_commit_message_or_nothing_staged_commits_nothing() {
    let mut user = User::with_changes();
    let before = user.git(&["rev-parse", "HEAD"]);
    user.press("c enter esc u c");
    assert!(user.app.dialog.is_none());
    assert!(user.screen(110, 24).contains("Nothing is staged"));
    assert_eq!(user.git(&["rev-parse", "HEAD"]), before);
}

#[test]
fn a_refused_commit_shows_why_and_keeps_the_message() {
    let mut user = User::with_changes();
    let hook = user.root.join(".git/hooks/pre-commit");
    std::fs::create_dir_all(hook.parent().unwrap()).unwrap();
    std::fs::write(&hook, "#!/bin/sh\necho lint\necho 'no semicolon'\nexit 1\n").unwrap();
    std::fs::set_permissions(&hook, std::fs::Permissions::from_mode(0o755)).unwrap();

    user.press("c");
    user.type_text("feat: one order");
    user.press("enter");
    let screen = user.screen(110, 24);
    assert!(screen.contains("Not committed") && screen.contains("no semicolon"));
    user.press("esc c");
    assert!(user.screen(110, 24).contains("feat: one order"));
}

#[test]
fn switching_branches_asks_first() {
    let mut user = User::with_changes();
    user.press("3 j enter esc");
    assert_eq!(user.git(&["branch", "--show-current"]), "main\n");
    user.press("enter enter");
    assert_eq!(user.git(&["branch", "--show-current"]), "feature/audit\n");
    // Uncommitted work comes along.
    assert!(user.read("src/users.ts").contains("second"));
}

#[test]
fn a_switch_that_would_lose_work_is_refused() {
    let mut user = User::with_changes();
    user.write("README.md", "Not committed\n");
    user.press("3 j enter enter");
    assert_eq!(user.git(&["branch", "--show-current"]), "main\n");
    assert_eq!(user.read("README.md"), "Not committed\n");
    assert!(user.screen(110, 24).contains("Not switched"));
}

#[test]
fn creates_a_branch() {
    let mut user = User::with_changes();
    user.press("3 N");
    user.type_text("fix/orders");
    user.press("enter");
    assert_eq!(user.git(&["branch", "--show-current"]), "fix/orders\n");
}

#[test]
fn opens_the_editor_at_the_first_change() {
    let mut user = User::with_changes();
    user.press("j j e tab n e");
    let edit = |line| Effect::Edit {
        file: PathBuf::from("src/users.ts"),
        line,
    };
    assert_eq!(user.opened, [edit(3), edit(28)]);
}

#[test]
fn the_screen_follows_changes_made_elsewhere() {
    let mut user = User::with_changes();
    user.press("j j");
    user.write("src/another.ts", "export {};\n");
    let news = ClientEvent::Message(ServerMessage::WorkspaceChanged);
    user.send(AppEvent::Daemon(news));

    let screen = user.screen(110, 24);
    assert!(screen.contains("another.ts"));
    // The cursor is still on the same file.
    assert!(screen.contains("src/users.ts +"));
}

#[test]
fn blame_opens_the_commit_and_goes_back() {
    let mut user = User::with_changes();
    user.press("j j b enter");
    assert!(user.screen(110, 24).contains("feat: users and orders"));
    user.press("esc");
    assert!(user.screen(110, 24).contains("Ada Lovelace"));
    user.press("esc");
    assert!(user.app.pages.is_empty());
}

#[test]
fn long_histories_load_in_pages() {
    let mut user = User::new();
    let mut script = String::new();
    for number in 1..=450 {
        script += "commit refs/heads/main\ncommitter Ada <ada@example.com> 1767225600 +0000\n";
        script += &format!("data <<END\nchange {number}\nEND\n\n");
    }
    user.write(".git/script", &script);
    let input = std::fs::File::open(user.root.join(".git/script")).unwrap();
    let mut import = std::process::Command::new("git");
    import
        .arg("-C")
        .arg(&user.root)
        .args(["fast-import", "--quiet"]);
    assert!(import.stdin(input).status().unwrap().success());

    user.press("2");
    for _ in 0..4 {
        user.press("G");
    }
    let screen = user.screen(110, 24);
    assert!(screen.contains("change 1 ") && !screen.contains("change 450"));
}

#[test]
fn control_c_quits_even_while_typing() {
    let mut user = User::with_changes();
    user.press("c q");
    assert!(!user.app.should_quit);
    user.press("ctrl+c");
    assert!(user.app.should_quit);
}

#[test]
fn a_typed_message_can_be_finished_in_the_editor() {
    let mut user = User::with_changes();
    user.press("c");
    user.type_text("feat: x");
    user.press("ctrl+o");
    assert_eq!(user.opened, [Effect::CommitInEditor("feat: x".to_owned())]);
}
