use knockon_client::ClientEvent;
use knockon_protocol::ServerMessage;

use super::impact::pages;
use super::user::User;
use crate::app::{Page, Tab};
use crate::dialogs::Dialog;
use crate::effect::Effect;
use crate::event::AppEvent;

const SPEC: &str = "describe('Users', () => {\n  it('finds one', () => {});\n});\n";

/// A shop with scripts, tests and a package of its own for the interface.
fn shop() -> User {
    let mut user = User::with_code();
    user.write(
        "package.json",
        r#"{"scripts": {"dev": "nest start --watch", "build": "nest build", "test": "jest"}}"#,
    );
    user.write("pnpm-lock.yaml", "");
    user.write(
        "apps/web/package.json",
        r#"{"scripts": {"dev": "vite", "lint": "eslint ."}}"#,
    );
    user.write("src/users.spec.ts", SPEC);
    user.commit("feat: scripts");
    user.refresh();
    user
}

fn trusted_shop() -> User {
    let mut user = shop();
    user.app.is_trusted = Some(true);
    user
}

fn started(user: &User) -> Vec<&str> {
    let started = user.started.iter();
    started.map(|(_, program, _)| &*program.shown).collect()
}

#[test]
fn scripts_wait_in_a_list_and_run_beside_it() {
    let mut user = trusted_shop();
    user.press("7");
    insta::assert_snapshot!(user.screen(110, 16));
    user.press("enter");
    assert_eq!(started(&user), ["pnpm run dev"]);
    assert_eq!(user.started[0].1.folder, user.root);
    user.print("Nest application started\nListening on 3000\n");
    insta::assert_snapshot!(user.screen(110, 16));
}

#[test]
fn nothing_of_the_project_runs_before_a_clear_yes() {
    let mut user = shop();
    user.press("7 enter");
    insta::assert_snapshot!(user.screen(110, 18));
    // Neither enter nor no is a yes.
    user.press("enter n");
    assert!(started(&user).is_empty());
    assert_eq!(user.daemon.is_allowed, None);

    user.press("enter y");
    assert_eq!(started(&user), ["pnpm run dev"]);
    assert_eq!(user.daemon.is_allowed, Some(true));
    user.press("j j enter");
    assert_eq!(started(&user).len(), 2);
}

#[test]
fn an_earlier_yes_is_remembered() {
    let mut user = shop();
    user.daemon.is_allowed = Some(true);
    user.app.is_trusted = None;
    user.become_ready();
    user.press("7 enter");
    assert_eq!(started(&user), ["pnpm run dev"]);
}

#[test]
fn a_shell_of_the_user_needs_no_permission() {
    let mut user = shop();
    user.press("7 t");
    assert_eq!(user.started.len(), 1);
    assert!(user.app.dialog.is_none());
    // It takes keys at once.
    user.press("l s enter");
    assert_eq!(user.typed(), "ls\r");
}

#[test]
fn every_key_goes_to_the_program_until_the_user_leaves() {
    let mut user = trusted_shop();
    user.press("7 enter enter");
    user.press("q ? 1 esc tab ctrl+c");
    assert_eq!(user.typed(), "q?1\x1b\t\x03");
    assert_eq!(user.app.tab, Tab::Run);
    assert!(!user.app.should_quit);
    user.press("ctrl+g 1");
    assert_eq!(user.typed(), "");
    assert_eq!(user.app.tab, Tab::Changes);
}

#[test]
fn the_first_key_after_a_program_ended_does_nothing() {
    let mut user = trusted_shop();
    user.press("7 enter enter");
    assert!(user.screen(90, 14).contains("every other key goes to it"));
    user.end(0);
    assert!(user.screen(90, 14).contains("any key back to the list"));
    user.press("q");
    assert!(!user.app.should_quit);
    assert!(user.app.dialog.is_none());
    user.press("q");
    assert!(user.app.should_quit);
}

#[test]
fn quitting_asks_while_something_runs() {
    let mut user = trusted_shop();
    user.press("7 enter q");
    insta::assert_snapshot!(user.screen(90, 14));
    user.press("esc");
    assert!(!user.app.should_quit);
    user.press("ctrl+c");
    assert!(!user.app.should_quit);
    user.press("ctrl+c");
    assert!(user.app.should_quit);
}

#[test]
fn a_running_script_is_not_started_twice() {
    let mut user = trusted_shop();
    user.press("7 enter j j enter");
    assert_eq!(started(&user), ["pnpm run dev", "pnpm run build"]);
    // Back to the first script, which still runs.
    user.press("g j j j enter");
    assert_eq!(started(&user).len(), 2);
}

#[test]
fn output_leads_to_the_code_that_it_names() {
    let mut user = trusted_shop();
    user.press("7 enter");
    user.print("ready\nError: no\n  at find (src/users.ts:3:5)\n  at x (/usr/lib/a.js:1:1)\n");
    user.press("n");
    insta::assert_snapshot!(user.screen(110, 12));
    user.press("e");
    let file = user.root.join("src/users.ts");
    assert_eq!(user.opened, [Effect::Edit { file, line: 3 }]);
    user.press("enter");
    assert!(matches!(user.app.pages.as_slice(), [Page::Code(_)]));
}

#[test]
fn the_test_under_the_cursor_runs_and_escape_goes_back() {
    let mut user = trusted_shop();
    user.press("f");
    user.type_text("users.spec");
    user.press("enter j t");
    let wanted = "jest -t 'Users finds one$' --runTestsByPath src/users.spec.ts";
    assert_eq!(started(&user), [wanted]);
    assert!(matches!(
        user.app.pages.as_slice(),
        [Page::Code(_), Page::Run]
    ));
    user.press("esc");
    assert!(matches!(user.app.pages.as_slice(), [Page::Code(_)]));

    user.press("T");
    assert_eq!(started(&user)[1], "jest --runTestsByPath src/users.spec.ts");
    user.press("esc");
    user.end(1);
    assert!(user.screen(110, 12).contains("failed with exit code 1"));
}

#[test]
fn code_without_tests_says_where_to_look() {
    let mut user = trusted_shop();
    user.press("f");
    user.type_text("orders.ts");
    user.press("enter t");
    assert!(started(&user).is_empty());
    assert!(user.screen(110, 12).contains("orders.ts holds no tests"));
}

#[test]
fn impact_runs_the_tests_that_a_change_reaches() {
    let mut user = trusted_shop();
    user.daemon.impact = pages(&user);
    user.write("src/orders.ts", "export {};\n");
    let changed = ClientEvent::Message(ServerMessage::WorkspaceChanged);
    user.send(AppEvent::Daemon(changed));
    user.press("5 t");
    let file = "jest --runTestsByPath test/orders.spec.ts";
    assert_eq!(started(&user), [file]);
    // Below the error is the test itself.
    user.press("esc enter j t");
    let one = "jest -t 'Orders places an order$' --runTestsByPath test/orders.spec.ts";
    assert_eq!(started(&user), [file, one]);
}

#[test]
fn programs_can_stay_on_screen_together() {
    let mut user = trusted_shop();
    user.press("7 enter v");
    user.print("server\n");
    user.press("j j enter");
    user.print("compiled\n");
    user.end(2);
    insta::assert_snapshot!(user.screen(110, 16));
}

#[test]
fn the_filter_finds_a_script_in_any_package() {
    let mut user = trusted_shop();
    user.press("7 /");
    user.type_text("web dev");
    insta::assert_snapshot!(user.screen(90, 12));
    user.press("enter enter");
    assert_eq!(started(&user), ["pnpm run dev"]);
    assert_eq!(user.started[0].1.folder, user.root.join("apps/web"));
}

#[test]
fn a_stopped_program_can_run_again_or_go_away() {
    let mut user = trusted_shop();
    user.press("7 enter R");
    // It has to end first, as two servers can't share a port.
    assert_eq!(started(&user).len(), 1);
    user.end(143);
    assert_eq!(started(&user).len(), 2);
    user.press("x");
    user.end(143);
    assert!(user.app.dialog.is_none());
    assert!(user.screen(110, 16).contains("stopped"));
    user.press("x");
    assert!(!user.screen(110, 16).contains("Started"));
}

#[test]
fn a_question_about_running_never_hides_behind_the_terminal() {
    let mut user = shop();
    user.press("7 t ctrl+g");
    user.press("j j enter");
    assert!(matches!(user.app.dialog, Some(Dialog::Run(_))));
}

#[test]
fn programs_keep_their_colours_and_wide_letters() {
    let mut user = trusted_shop();
    user.press("7 enter");
    user.print("\x1b[31mQ\x1b[0m用X\x1b[41mW\x1b[0m\x1b[38;2;1;2;3mZ\x1b[0m\n");
    let buffer = user.buffer(110, 16);
    let program = crate::theme::for_tests().program;
    let find = |symbol: &str| {
        let cells = buffer.content.iter().enumerate();
        let mut wanted = cells.filter(|(index, cell)| index / 110 == 2 && cell.symbol() == symbol);
        wanted
            .next()
            .map(|(index, cell)| (index % 110, cell))
            .unwrap()
    };
    let (_, red) = find("Q");
    assert_eq!(Some(red.fg), program.front(Some(1), None));
    assert_eq!(find("X").0, find("用").0 + 2);
    assert_eq!(Some(find("W").1.bg), program.back(1));
    assert_eq!(find("Z").1.fg, ratatui::style::Color::Rgb(1, 2, 3));
}
