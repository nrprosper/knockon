use knockon_client::ClientEvent;
use knockon_protocol::{IndexState, ProtocolVersion, Query, ServerMessage};

use super::daemon::problem;
use super::user::User;
use crate::effect::Effect;
use crate::event::AppEvent;

fn asked(user: &User, wanted: fn(&Query) -> bool) -> usize {
    user.daemon
        .asked
        .iter()
        .filter(|query| wanted(query))
        .count()
}

#[test]
fn finds_a_file_and_opens_it_at_a_line() {
    let mut user = User::with_code();
    user.press("f");
    // The changed file comes first.
    assert!(
        user.screen(100, 20)
            .lines()
            .nth(2)
            .unwrap()
            .contains("orders.ts")
    );
    user.type_text("users:2");
    insta::assert_snapshot!(user.screen(100, 14));
    user.press("enter e");
    let file = user.root.join("src/users.ts");
    assert_eq!(user.opened, [Effect::Edit { file, line: 2 }]);
}

#[test]
fn goes_from_a_symbol_to_its_usages_and_back() {
    let mut user = User::with_code();
    user.press("s");
    user.type_text("find");
    assert!(user.screen(100, 20).contains("Users"));
    user.press("enter");
    insta::assert_snapshot!(user.screen(100, 14));

    // On the declaration itself, enter shows who uses it.
    user.press("enter");
    insta::assert_snapshot!(user.screen(110, 14));
    user.press("g enter");
    let screen = user.screen(100, 14);
    assert!(screen.contains("src/orders.ts") && screen.contains("line 4"));
    user.press("esc esc");
    assert!(user.screen(100, 14).contains("src/users.ts"));
    user.press("esc");
    assert!(user.app.pages.is_empty());
}

#[test]
fn a_line_of_a_diff_leads_to_the_definition() {
    let mut user = User::with_code();
    user.press("tab enter");
    assert!(user.screen(100, 14).contains("line 4"));
    // The cursor starts on `users`, and `find` is next.
    user.press("l enter");
    let screen = user.screen(100, 14);
    assert!(
        screen.contains("src/users.ts") && screen.contains("line 2"),
        "{screen}"
    );
}

#[test]
fn moves_between_names_over_line_ends() {
    let mut user = User::with_code();
    user.press("f");
    user.type_text("users");
    user.press("enter g");
    let name = |user: &User| match user.app.pages.last() {
        Some(crate::app::Page::Code(page)) => page.name().unwrap().0,
        _ => panic!("no code is open"),
    };
    let mut seen = vec![name(&user)];
    for _ in 0..4 {
        user.press("l");
        seen.push(name(&user));
    }
    assert_eq!(seen, ["Users", "find", "id", "number", "User"]);
    user.press("h h h h h h");
    assert_eq!(name(&user), "Users");
}

#[test]
fn the_outline_jumps_inside_a_file() {
    let mut user = User::with_code();
    user.press("f");
    user.type_text("users");
    user.press("enter o");
    assert!(user.screen(100, 14).contains("In this file"));
    user.type_text("fin");
    user.press("enter");
    assert!(user.screen(100, 14).contains("line 2"));
}

#[test]
fn nothing_found_is_said_in_the_footer() {
    let mut user = User::with_code();
    user.press("s");
    user.type_text("find");
    user.press("enter i");
    assert!(user.screen(100, 14).contains("Nothing implements find"));
}

#[test]
fn errors_in_changed_files_show_up_by_themselves() {
    let user = &mut User::with_code();
    let header = user.screen(120, 14).lines().next().unwrap().to_owned();
    assert!(header.contains("Problems 1"), "{header}");
    user.daemon.is_allowed = Some(false);
    user.press("4");
    insta::assert_snapshot!(user.screen(120, 16));
}

#[test]
fn the_projects_own_typescript_needs_a_clear_yes() {
    let mut user = User::with_code();
    let confirms = |user: &User| asked(user, |query| matches!(query, Query::Confirm { .. }));
    user.press("4");
    insta::assert_snapshot!(user.screen(110, 20));
    user.press("enter space");
    assert_eq!((user.daemon.is_allowed, confirms(&user)), (None, 0));
    user.press("n");
    assert_eq!((user.daemon.is_allowed, confirms(&user)), (Some(false), 0));
    assert!(user.screen(120, 14).contains("not checked with 5.9.3"));

    user.press("1 4");
    assert!(user.app.dialog.is_none(), "asked a second time");
    user.press("t y");
    assert_eq!((user.daemon.is_allowed, confirms(&user)), (Some(true), 1));
    assert!(user.screen(120, 14).contains("TypeScript 5.9.3 agrees"));
}

#[test]
fn differences_between_the_two_versions_are_marked() {
    let mut user = User::with_code();
    let file = user.root.join("src/orders.ts");
    user.daemon.is_allowed = Some(true);
    user.daemon.confirmed = vec![problem(file, 2, (1, 2), "Only the old one sees this.")];
    user.press("4");
    insta::assert_snapshot!(user.screen(120, 12));
}

#[test]
fn checks_everything_only_when_asked() {
    let mut user = User::with_code();
    user.daemon.is_allowed = Some(true);
    let file = user.root.join("src/users.ts");
    user.daemon.other_problems = vec![problem(file, 3, (5, 9), "Cannot find name 'none'.")];
    user.press("4");
    let everything = |user: &User| asked(user, |query| *query == Query::AllProblems);
    assert_eq!(everything(&user), 0);
    user.press("a");
    assert_eq!(everything(&user), 1);
    assert!(
        user.screen(120, 14)
            .contains("2 errors in the whole project")
    );

    let changed = ClientEvent::Message(ServerMessage::WorkspaceChanged);
    user.send(AppEvent::Daemon(changed));
    assert_eq!(everything(&user), 1);
    let screen = user.screen(120, 14);
    assert!(screen.contains("files changed since") && screen.contains("check again"));
}

#[test]
fn questions_wait_while_the_project_loads() {
    let mut user = User::with_code();
    let state = IndexState::Indexing { done: 1, total: 2 };
    user.send(AppEvent::Daemon(ClientEvent::Message(
        ServerMessage::Index { state },
    )));
    user.daemon.asked.clear();
    user.press("s");
    user.type_text("find");
    assert_eq!(user.daemon.asked, []);
    assert!(
        user.screen(100, 14)
            .contains("Waiting for the project to load")
    );
    user.become_ready();
    let symbols = |query: &Query| matches!(query, Query::Symbols { text } if text == "find");
    assert_eq!(asked(&user, symbols), 1);
    assert!(user.screen(100, 14).contains("Users"));
}

#[test]
fn an_older_daemon_is_never_asked_what_it_cant_know() {
    let mut user = User::with_code();
    user.daemon.asked.clear();
    let connected = ClientEvent::Connected {
        root: user.root.clone(),
        pid: 1,
        version: ProtocolVersion { major: 1, minor: 1 },
    };
    user.send(AppEvent::Daemon(connected));
    user.press("s f");
    user.press("r");
    assert_eq!(user.daemon.asked, []);
    assert!(user.screen(130, 14).contains("older knockon"));
}

#[test]
fn a_deleted_file_is_explained() {
    let mut user = User::with_code();
    user.press("f");
    user.type_text("users");
    std::fs::remove_file(user.root.join("src/users.ts")).unwrap();
    user.press("enter");
    assert!(user.screen(100, 14).contains("No such file"));
}

#[test]
fn enter_waits_for_the_results_of_a_fast_typist() {
    let mut user = User::with_code();
    let loading = || {
        let state = IndexState::Indexing { done: 1, total: 2 };
        AppEvent::Daemon(ClientEvent::Message(ServerMessage::Index { state }))
    };
    user.send(loading());
    user.press("s");
    user.type_text("find");
    user.press("enter");
    assert!(user.app.pages.is_empty() && user.app.finder.is_some());
    user.become_ready();
    assert!(user.screen(100, 14).contains("line 2"));
    assert!(user.app.finder.is_none());

    // Typing on takes the wish back.
    user.press("esc");
    user.send(loading());
    user.press("s");
    user.type_text("fin");
    user.press("enter");
    user.type_text("d");
    user.become_ready();
    assert!(user.app.finder.is_some() && user.app.pages.is_empty());
}

#[test]
fn a_failed_second_opinion_says_why() {
    let mut user = User::with_code();
    user.daemon.is_allowed = Some(true);
    user.daemon.confirm_failure = Some("it crashed".to_owned());
    user.press("4");
    assert!(
        user.screen(130, 14)
            .contains("can't check this: it crashed")
    );
}
