use knockon_client::ClientEvent;
use knockon_protocol::{
    ClientMessage, ImpactPage, Location, NewParameter, NewProblem, PlanNote, ProtocolVersion, Query,
};

use super::daemon::problem;
use super::user::User;
use crate::app::{Message, Page};
use crate::effect::Effect;
use crate::event::AppEvent;
use crate::questions::Topic;

fn checked() -> ImpactPage {
    ImpactPage {
        last: true,
        ..ImpactPage::default()
    }
}

/// Someone who reads the declaration of `find`.
fn on_find() -> User {
    let mut user = User::with_code();
    user.daemon.broken = vec![checked()];
    user.press("f");
    user.type_text("users:2");
    user.press("enter");
    user
}

fn type_name(user: &mut User, name: &str) {
    user.press("R backspace backspace backspace backspace");
    user.type_text(name);
    user.press("enter");
}

fn writes(user: &User) -> usize {
    let asked = user.daemon.asked.iter();
    asked
        .filter(|query| matches!(query, Query::Apply { .. }))
        .count()
}

fn message(user: &User) -> &str {
    match &user.app.message {
        Some(Message::Done(text) | Message::Problem(text)) => text,
        None => "",
    }
}

fn problem_in_orders(user: &User) -> NewProblem {
    let file = user.root.join("src/orders.ts");
    NewProblem {
        problem: problem(file, 4, (23, 27), "Property 'find' does not exist"),
        changes: Vec::new(),
    }
}

#[test]
fn a_rename_is_shown_before_it_is_written_and_can_be_undone() {
    let mut user = on_find();
    let before = (user.read("src/users.ts"), user.read("src/orders.ts"));
    type_name(&mut user, "load");
    insta::assert_snapshot!(user.screen(110, 18));
    // Neither a second enter nor any other key writes files.
    user.press("enter space tab j k n p");
    assert_eq!(writes(&user), 0);
    assert_eq!(user.read("src/users.ts"), before.0);

    user.press("y");
    assert_eq!(message(&user), "Done: 2 files written. U undoes it");
    assert!(user.read("src/users.ts").contains("load(id: number)"));
    assert!(user.read("src/orders.ts").contains("users.load(id)"));
    assert!(user.screen(110, 18).contains("load(id: number)"));

    user.press("U");
    assert!(user.read("src/users.ts").contains("load(id: number)"));
    user.press("y");
    let after = (user.read("src/users.ts"), user.read("src/orders.ts"));
    assert_eq!(after, before);
    user.press("U");
    assert_eq!(message(&user), "There is no refactoring to undo");
    assert!(matches!(user.app.pages.as_slice(), [Page::Code(_)]));
}

#[test]
fn escape_writes_nothing() {
    let mut user = on_find();
    let before = user.read("src/users.ts");
    type_name(&mut user, "load");
    user.press("esc y");
    assert_eq!((writes(&user), user.read("src/users.ts")), (0, before));
    assert!(matches!(user.app.pages.as_slice(), [Page::Code(_)]));
}

#[test]
fn what_breaks_is_listed_with_what_was_left_alone() {
    let mut user = on_find();
    user.daemon.notes = vec![PlanNote {
        text: "still says find".to_owned(),
        location: Location {
            file: user.root.join("README.md"),
            line: 7,
            column: 1,
        },
    }];
    let mut found = checked();
    found.problems = vec![problem_in_orders(&user)];
    user.daemon.broken = vec![found];
    type_name(&mut user, "load");
    insta::assert_snapshot!(user.screen(110, 18));
    user.press("tab j e");
    let file = user.root.join("README.md");
    assert_eq!(user.opened, [Effect::Edit { file, line: 7 }]);
}

#[test]
fn a_check_that_is_still_running_says_so() {
    let mut user = on_find();
    user.daemon.broken.clear();
    type_name(&mut user, "load");
    let screen = user.screen(110, 18);
    assert!(screen.contains("Checking what this breaks"), "{screen}");
    assert!(!screen.contains("Breaks nothing"), "{screen}");
}

#[test]
fn a_file_moves_and_stays_open() {
    let mut user = on_find();
    user.press("M");
    insta::assert_snapshot!(user.screen(110, 18));
    user.press("tab");
    assert!(user.screen(110, 18).contains("Move the folder src"));
    user.press("tab");
    for _ in "users.ts".chars() {
        user.press("backspace");
    }
    user.type_text("people/users.ts");
    user.press("enter y");
    assert!(user.read("src/people/users.ts").contains("class Users"));
    let screen = user.screen(110, 18);
    assert!(
        screen.contains("src/people/users.ts") && screen.contains("class Users"),
        "{screen}"
    );
}

#[test]
fn parameters_are_added_removed_and_reordered() {
    let mut user = on_find();
    user.press("P");
    user.press("a");
    user.type_text("quick: boolean");
    user.press("enter");
    user.type_text("true");
    insta::assert_snapshot!(user.screen(110, 12));
    user.press("enter K j d");
    let screen = user.screen(110, 12);
    assert!(screen.contains("find(quick: boolean"), "{screen}");
    user.press("j d p");
    let Some(Query::ChangeSignature { parameters, .. }) = user.daemon.asked.last() else {
        panic!("{:?}", user.daemon.asked.last());
    };
    let new = NewParameter {
        from: None,
        text: "quick: boolean".to_owned(),
        argument: Some("true".to_owned()),
    };
    assert_eq!(parameters, &[new]);
    user.press("esc");
    assert!(matches!(user.app.pages.last(), Some(Page::Signature(_))));
}

#[test]
fn letters_are_text_while_a_parameter_is_typed() {
    let mut user = on_find();
    user.press("P enter");
    user.type_text("q1U");
    user.send(AppEvent::Paste("?".to_owned()));
    assert!(!user.app.should_quit);
    user.press("enter");
    let screen = user.screen(110, 12);
    assert!(screen.contains("find(id: numberq1U?, deep?"), "{screen}");
    // Leaving a new one empty takes it away again.
    user.press("a esc");
    assert!(user.screen(110, 12).contains("numberq1U?, deep?: boolean)"));
}

#[test]
fn a_refused_write_makes_a_new_plan() {
    let mut user = on_find();
    type_name(&mut user, "load");
    let reason = "users.ts was edited in the meantime. Nothing was changed";
    user.daemon.write_failure = Some(reason.to_owned());
    user.press("y");
    assert_eq!(message(&user), reason);
    assert!(matches!(user.app.pages.last(), Some(Page::Preview(_))));
    user.press("y");
    assert!(user.read("src/users.ts").contains("load(id: number)"));
}

#[test]
fn a_lost_daemon_never_gets_an_old_confirmation() {
    let mut user = on_find();
    type_name(&mut user, "load");
    // The answer never comes, because the daemon stops first.
    let sent = user
        .app
        .questions
        .ask(Topic::Apply, Query::Apply { plan: 0 });
    assert_eq!(sent.len(), 1);
    let reason = "closed".to_owned();
    user.send(AppEvent::Daemon(ClientEvent::Disconnected { reason }));
    assert!(message(&user).contains("stopped while it was writing"));
    let again = user.app.questions.set_ready(true);
    let is_write = |message: &ClientMessage| {
        matches!(
            message,
            ClientMessage::Request {
                query: Query::Apply { .. },
                ..
            }
        )
    };
    assert!(!again.iter().any(is_write));
}

#[test]
fn a_new_daemon_makes_its_own_plan() {
    let mut user = on_find();
    type_name(&mut user, "load");
    let reason = "closed".to_owned();
    user.send(AppEvent::Daemon(ClientEvent::Disconnected { reason }));
    user.press("y");
    assert_eq!(writes(&user), 0);
    user.become_ready();
    user.press("y");
    assert_eq!(writes(&user), 1);
    assert!(user.read("src/users.ts").contains("load(id: number)"));
}

#[test]
fn an_older_daemon_cant_refactor() {
    let mut user = on_find();
    let connected = ClientEvent::Connected {
        root: user.root.clone(),
        pid: 1,
        version: ProtocolVersion { major: 1, minor: 4 },
    };
    user.send(AppEvent::Daemon(connected));
    type_name(&mut user, "load");
    assert!(message(&user).contains("older knockon"));
    assert!(matches!(user.app.pages.as_slice(), [Page::Code(_)]));
}
