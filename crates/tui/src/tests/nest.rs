use knockon_client::ClientEvent;
use knockon_protocol::{
    GuardLevel, IndexState, Location, MissingProvider, NestGuard, NestModule, NestName, NestPage,
    NestProvider, NestRoute, ProtocolVersion, Query, ServerMessage,
};

use super::user::User;
use crate::app::Page;
use crate::effect::Effect;
use crate::event::AppEvent;

fn at(user: &User, file: &str, line: u32) -> Location {
    let file = user.root.join(file);
    let column = 1;
    Location { file, line, column }
}

fn name(name: &str, location: Option<Location>) -> NestName {
    let name = name.to_owned();
    NestName { name, location }
}

fn module(user: &User, title: &str, file: &str) -> NestModule {
    NestModule {
        name: title.to_owned(),
        location: at(user, file, 1),
        is_global: false,
        imports: Vec::new(),
        controllers: Vec::new(),
        providers: Vec::new(),
        exports: Vec::new(),
        is_partial: false,
    }
}

/// Orders ask for users, but their module doesn't import them.
fn pages(user: &User) -> Vec<NestPage> {
    let orders_class = at(user, "src/orders.ts", 1);
    let mut users = module(user, "UsersModule", "src/users.ts");
    users.is_global = true;
    users.providers = vec![NestProvider {
        token: "USERS".to_owned(),
        implementation: "Users".to_owned(),
        location: at(user, "src/users.ts", 1),
        is_exported: true,
        used_by: vec![name("Orders", Some(orders_class.clone()))],
    }];
    let mut orders = module(user, "OrdersModule", "src/orders.ts");
    orders.is_partial = true;
    orders.imports = vec![
        name("UsersModule", Some(users.location.clone())),
        name("ConfigModule", None),
    ];
    orders.controllers = vec![name("Orders", Some(orders_class))];
    let guard = |name: &str, level| NestGuard {
        name: name.to_owned(),
        location: None,
        level,
    };
    let route = |method: &str, path: &str, line, guards| NestRoute {
        method: method.to_owned(),
        path: path.to_owned(),
        own_path: path.to_owned(),
        handler: "Orders.place".to_owned(),
        location: at(user, "src/orders.ts", line),
        module: Some("OrdersModule".to_owned()),
        in_app: true,
        guards,
    };
    let guards = vec![
        guard("ThrottlerGuard", GuardLevel::App),
        guard("AuthGuard", GuardLevel::Controller),
        guard("OwnerGuard", GuardLevel::Route),
    ];
    let mut lonely = route("DELETE", "/orders/:id", 4, Vec::new());
    lonely.module = None;
    lonely.in_app = false;
    vec![
        NestPage {
            modules: vec![orders],
            routes: vec![route("GET", "/orders", 1, Vec::new())],
            missing: vec![MissingProvider {
                class: "Orders".to_owned(),
                needs: "Mailer".to_owned(),
                module: "OrdersModule".to_owned(),
                location: at(user, "src/orders.ts", 2),
            }],
            last: false,
        },
        NestPage {
            modules: vec![users],
            routes: vec![route("POST", "/orders", 3, guards), lonely],
            missing: Vec::new(),
            last: true,
        },
    ]
}

fn with_nest() -> User {
    let mut user = User::with_code();
    user.daemon.nest = pages(&user);
    user
}

fn edit(user: &mut User) {
    let changed = ClientEvent::Message(ServerMessage::WorkspaceChanged);
    user.send(AppEvent::Daemon(changed));
}

fn asked(user: &User) -> usize {
    let asked = user.daemon.asked.iter();
    asked.filter(|query| **query == Query::Nest).count()
}

#[test]
fn routes_come_with_their_guards() {
    let mut user = with_nest();
    user.press("6 j");
    insta::assert_snapshot!(user.screen(130, 16));
}

#[test]
fn modules_show_what_is_missing() {
    let mut user = with_nest();
    user.press("6 a");
    insta::assert_snapshot!(user.screen(130, 16));
}

#[test]
fn providers_show_who_uses_them() {
    let mut user = with_nest();
    user.press("6 a a");
    insta::assert_snapshot!(user.screen(130, 14));
}

#[test]
fn a_route_without_a_module_says_so() {
    let mut user = with_nest();
    user.press("6 G");
    let screen = user.screen(130, 16);
    assert!(
        screen.contains("not in an app") && screen.contains("No module has this controller"),
        "{screen}"
    );
}

#[test]
fn opens_the_code_from_both_sides() {
    let mut user = with_nest();
    user.press("6 j enter");
    assert!(matches!(user.app.pages.last(), Some(Page::Code(_))));
    assert!(user.screen(130, 16).contains("line 3"));
    // From the handler, over the guards of a library, to the module.
    user.press("esc tab G enter");
    let screen = user.screen(130, 16);
    assert!(
        screen.contains("src/orders.ts") && screen.contains("line 1"),
        "{screen}"
    );
    user.press("esc tab e");
    let file = user.root.join("src/orders.ts");
    assert_eq!(user.opened, [Effect::Edit { file, line: 3 }]);
}

#[test]
fn a_filter_takes_every_letter() {
    let mut user = with_nest();
    user.press("6 /");
    user.type_text("q del");
    assert!(!user.app.should_quit);
    assert!(user.screen(130, 16).contains("Nothing fits this filter"));
    user.press("backspace backspace backspace backspace backspace");
    user.type_text("ord post");
    user.press("enter");
    let screen = user.screen(130, 16);
    assert!(
        screen.contains("POST") && !screen.contains("DELETE"),
        "{screen}"
    );
    user.press("esc");
    assert!(user.screen(130, 16).contains("DELETE"));
}

#[test]
fn pasted_text_goes_into_the_filter() {
    let mut user = with_nest();
    user.press("6 /");
    user.send(AppEvent::Paste("delete".to_owned()));
    let screen = user.screen(130, 16);
    assert!(
        screen.contains("DELETE") && !screen.contains("POST"),
        "{screen}"
    );
}

#[test]
fn the_app_is_read_only_when_it_is_looked_at() {
    let mut user = with_nest();
    edit(&mut user);
    assert_eq!(asked(&user), 0);
    user.press("6 r 1 6");
    assert_eq!(asked(&user), 1);
    edit(&mut user);
    assert_eq!(asked(&user), 2);
}

#[test]
fn old_results_stay_until_new_ones_are_complete() {
    let mut user = with_nest();
    user.press("6");
    user.daemon.nest.truncate(1);
    edit(&mut user);
    let screen = user.screen(130, 16);
    assert!(
        screen.contains("DELETE") && screen.contains("reading"),
        "{screen}"
    );
}

#[test]
fn an_answer_cut_off_by_indexing_is_asked_again() {
    let mut user = with_nest();
    let whole = std::mem::take(&mut user.daemon.nest);
    user.daemon.nest = whole[..1].to_vec();
    user.press("6");
    user.daemon.nest = whole;
    let state = IndexState::Starting;
    user.send(AppEvent::Daemon(ClientEvent::Message(
        ServerMessage::Index { state },
    )));
    user.become_ready();
    let screen = user.screen(130, 16);
    assert!(
        screen.contains("Routes  3") && !screen.contains("reading"),
        "{screen}"
    );
}

#[test]
fn other_projects_are_told_there_is_nothing() {
    let mut user = User::with_code();
    user.daemon.nest = vec![NestPage {
        last: true,
        ..NestPage::default()
    }];
    user.press("6");
    let screen = user.screen(130, 16);
    assert!(
        screen.contains("This project has no NestJS modules or controllers"),
        "{screen}"
    );
}

#[test]
fn an_older_daemon_that_cant_answer_is_explained() {
    let mut user = with_nest();
    let connected = ClientEvent::Connected {
        root: user.root.clone(),
        pid: 1,
        version: ProtocolVersion { major: 1, minor: 3 },
    };
    user.send(AppEvent::Daemon(connected));
    edit(&mut user);
    for tab in ["5", "6"] {
        user.press(tab);
        let screen = user.screen(130, 16);
        assert!(screen.contains("older knockon"), "{screen}");
    }
    assert_eq!(asked(&user), 0);
}
