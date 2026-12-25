use knockon_client::ClientEvent;
use knockon_protocol::{
    AffectedRoute, AffectedTest, ChangedSymbol, EditKind, ImpactPage, ImpactScope, Location,
    LostRoute, MissingProvider, NewProblem, Query, ServerMessage, SymbolKind, Usage,
};

use super::daemon::problem;
use super::user::User;
use crate::app::Page;
use crate::effect::Effect;
use crate::event::AppEvent;

fn at(user: &User, file: &str, line: u32) -> Location {
    let file = user.root.join(file);
    let column = 1;
    Location { file, line, column }
}

/// `find` is changed and breaks `place`, and `mail` is gone.
pub fn pages(user: &User) -> Vec<ImpactPage> {
    let change = |id, name: &str, container: Option<&str>, edit, location| ChangedSymbol {
        id,
        name: name.to_owned(),
        container: container.map(str::to_owned),
        kind: SymbolKind::Method,
        edit,
        location,
    };
    let message = "Object is possibly 'undefined'.\n  A detail.";
    let error = problem(user.root.join("src/orders.ts"), 4, (12, 30), message);
    let test = |change| AffectedTest {
        change: Some(change),
        name: "Orders › places an order".to_owned(),
        location: at(user, "test/orders.spec.ts", 12),
    };
    let usage = |line| Usage {
        change: 0,
        location: at(user, "src/orders.ts", line),
    };
    vec![
        ImpactPage {
            base: "the last commit".to_owned(),
            changes: vec![
                change(
                    0,
                    "find",
                    Some("Users"),
                    EditKind::Changed,
                    at(user, "src/users.ts", 2),
                ),
                change(
                    1,
                    "mail",
                    Some("User"),
                    EditKind::Removed,
                    at(user, "src/users.ts", 1),
                ),
            ],
            total: 3,
            ..ImpactPage::default()
        },
        ImpactPage {
            usages: vec![usage(4), usage(4), usage(2)],
            tests: vec![test(0), test(1)],
            done: 2,
            total: 3,
            ..ImpactPage::default()
        },
        ImpactPage {
            problems: vec![NewProblem {
                problem: error,
                changes: vec![0],
            }],
            done: 3,
            total: 3,
            last: true,
            ..ImpactPage::default()
        },
    ]
}

fn with_impact() -> User {
    let mut user = User::with_code();
    user.daemon.impact = pages(&user);
    user.daemon.staged_impact = pages(&user);
    edit(&mut user);
    user
}

fn edit(user: &mut User) {
    let changed = ClientEvent::Message(ServerMessage::WorkspaceChanged);
    user.send(AppEvent::Daemon(changed));
}

fn asked(user: &User, wanted: ImpactScope) -> usize {
    let mut asked = 0;
    for query in &user.daemon.asked {
        asked += usize::from(*query == Query::Impact { scope: wanted });
    }
    asked
}

#[test]
fn an_edit_shows_what_it_breaks_by_itself() {
    let mut user = with_impact();
    let header = user.screen(130, 16).lines().next().unwrap().to_owned();
    assert!(header.contains("Impact 1"), "{header}");
    user.press("5");
    insta::assert_snapshot!(user.screen(130, 16));
}

#[test]
fn each_change_shows_its_own_reach() {
    let mut user = with_impact();
    user.press("5 j j");
    let screen = user.screen(130, 16);
    assert!(
        !screen.contains("possibly") && screen.contains("places an order"),
        "{screen}"
    );
    user.press("k tab");
    // Headings are skipped on the way from the error to the usage.
    user.press("j j enter");
    let screen = user.screen(130, 16);
    assert!(
        screen.contains("src/orders.ts") && screen.contains("line 4"),
        "{screen}"
    );
    user.press("esc");
    assert!(user.app.pages.is_empty());
    user.press("g e");
    let file = user.root.join("src/orders.ts");
    assert_eq!(user.opened, [Effect::Edit { file, line: 4 }]);
}

#[test]
fn a_changed_symbol_opens_where_it_is() {
    let mut user = with_impact();
    user.press("5 j enter");
    assert!(matches!(user.app.pages.last(), Some(Page::Code(_))));
    assert!(user.screen(100, 12).contains("line 2"));
}

#[test]
fn narrow_terminals_show_one_half() {
    let mut user = with_impact();
    user.press("5");
    assert!(!user.screen(70, 12).contains("possibly"));
    user.press("enter");
    assert!(user.screen(70, 12).contains("possibly"));
}

#[test]
fn the_question_is_only_asked_again_after_an_edit() {
    let mut user = with_impact();
    let before = asked(&user, ImpactScope::Uncommitted);
    user.press("5 r 1 5");
    assert_eq!(asked(&user, ImpactScope::Uncommitted), before);
    edit(&mut user);
    assert_eq!(asked(&user, ImpactScope::Uncommitted), before + 1);
    user.press("a");
    assert_eq!(asked(&user, ImpactScope::Staged), 1);
    user.press("a a");
    assert_eq!(asked(&user, ImpactScope::Branch), 1);
}

#[test]
fn old_results_stay_until_new_ones_are_complete() {
    let mut user = with_impact();
    user.press("5");
    user.daemon.impact.truncate(1);
    edit(&mut user);
    let screen = user.screen(130, 16);
    assert!(
        screen.contains("1 new error") && screen.contains("checked 0 of 3"),
        "{screen}"
    );
}

#[test]
fn a_commit_says_what_it_breaks_before_it_is_made() {
    let mut user = with_impact();
    user.git(&["add", "--all"]);
    user.refresh();
    user.press("c");
    insta::assert_snapshot!(user.screen(100, 18));
    user.press("esc");
    user.daemon.staged_impact.truncate(1);
    user.press("c");
    assert!(user.screen(100, 18).contains("Checking what this breaks"));
    user.press("esc");
    user.daemon.staged_impact[0].last = true;
    user.press("c");
    assert!(user.screen(100, 18).contains("Breaks nothing"));
    // It never stands in the way.
    user.type_text("feat: mail");
    user.press("enter");
    assert!(user.git(&["log", "--oneline"]).contains("feat: mail"));
}

#[test]
fn without_edits_there_is_nothing_to_reach() {
    let mut user = User::with_code();
    user.daemon.impact = vec![ImpactPage {
        skipped: 2,
        last: true,
        ..ImpactPage::default()
    }];
    edit(&mut user);
    user.press("5");
    let screen = user.screen(130, 16);
    assert!(
        screen.contains("No code has changed since the last commit, only 2 other files"),
        "{screen}"
    );
}

/// The edit also takes a provider, a route and a guard away.
fn with_broken_app() -> User {
    let mut user = with_impact();
    let lost = |method: &str, path: &str, guards: &[&str]| LostRoute {
        method: method.to_owned(),
        path: path.to_owned(),
        handler: "UsersController.find".to_owned(),
        location: at(&user, "src/users.ts", 2),
        guards: guards.iter().map(|guard| (*guard).to_owned()).collect(),
    };
    let route = |change| AffectedRoute {
        change,
        method: "GET".to_owned(),
        path: "/users/:id".to_owned(),
        handler: "UsersController.find".to_owned(),
        location: at(&user, "src/users.ts", 2),
    };
    let page = ImpactPage {
        routes: vec![route(0), route(1)],
        missing: vec![MissingProvider {
            class: "Orders".to_owned(),
            needs: "Users".to_owned(),
            module: "OrdersModule".to_owned(),
            location: at(&user, "src/orders.ts", 2),
        }],
        lost_routes: vec![
            lost("GET", "/admin", &["AuthGuard"]),
            lost("DELETE", "/users/:id", &[]),
        ],
        ..ImpactPage::default()
    };
    user.daemon.impact.insert(1, page.clone());
    user.daemon.staged_impact.insert(1, page);
    edit(&mut user);
    user
}

#[test]
fn an_edit_that_breaks_the_app_says_how() {
    let mut user = with_broken_app();
    let header = user.screen(130, 24).lines().next().unwrap().to_owned();
    assert!(header.contains("Impact 4"), "{header}");
    user.press("5");
    insta::assert_snapshot!(user.screen(130, 24));
    user.press("tab j enter");
    let screen = user.screen(130, 24);
    assert!(
        screen.contains("src/orders.ts") && screen.contains("line 2"),
        "{screen}"
    );
}

#[test]
fn a_commit_that_breaks_the_app_says_so() {
    let mut user = with_broken_app();
    user.git(&["add", "--all"]);
    user.refresh();
    user.press("c");
    let screen = user.screen(100, 18);
    for text in [
        "1 new error, 1 missing provider, 1 lost route, 1 lost guard",
        "Orders needs Users",
        "GET /admin loses AuthGuard",
        "DELETE /users/:id is gone",
        "and 1 more, press 5 to see them",
    ] {
        assert!(screen.contains(text), "{text}: {screen}");
    }
}

#[test]
fn what_breaks_shows_even_when_no_symbol_changed() {
    let mut user = with_broken_app();
    user.daemon.impact = vec![ImpactPage {
        missing: user.daemon.impact[1].missing.clone(),
        last: true,
        ..ImpactPage::default()
    }];
    edit(&mut user);
    user.press("5");
    let screen = user.screen(130, 16);
    assert!(screen.contains("Users for Orders"), "{screen}");
}
