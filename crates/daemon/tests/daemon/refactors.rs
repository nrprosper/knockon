use std::path::{Path, PathBuf};
use std::time::Duration;
use std::{fs, thread};

use knockon_engine::{ChangeKind, FileChange};
use knockon_protocol::{Applied, ClientMessage, ErrorKind, Failure, Plan, Query, Response};

use crate::support::{Connection, FakeEngine, Project};
use crate::{LONG, ask};

fn started(engine: FakeEngine) -> (Project, PathBuf, Connection) {
    let project = Project::new();
    let file = project.root.join("a.ts");
    fs::write(&file, "const a = 1;\n").unwrap();
    project.serve(engine, LONG);
    let connection = project.connect();
    connection.wait_until_ready();
    (project, file, connection)
}

fn answer(connection: &Connection, query: Query) -> Response {
    connection.client.send(ask(1, query));
    connection.response().1
}

/// Asks for a plan, and reads everything that follows it.
fn plan(connection: &Connection, query: Query) -> Plan {
    let Response::Plan(plan) = answer(connection, query) else {
        panic!("no plan");
    };
    loop {
        match connection.response().1 {
            Response::Impact(page) if page.last => return plan,
            Response::Impact(_) => {}
            other => panic!("{other:?}"),
        }
    }
}

fn rename(file: &Path) -> Query {
    Query::Rename {
        file: file.to_owned(),
        line: 1,
        column: 7,
        name: "b".to_owned(),
    }
}

fn refusal(response: Response) -> String {
    match response {
        Response::Failed(Failure {
            error: ErrorKind::InvalidRequest,
            message,
        }) => message,
        other => panic!("{other:?}"),
    }
}

#[test]
fn nothing_is_written_until_a_plan_is_confirmed() {
    let engine = FakeEngine::default();
    let changes = engine.changes.clone();
    let (project, file, connection) = started(engine);
    let shown = plan(&connection, rename(&file));
    assert_eq!((shown.title.as_str(), shown.files), ("Rename a to b", 1));
    assert!(shown.patch.ends_with("-const a = 1;\n+const b = 1;\n"));
    assert_eq!(fs::read_to_string(&file).unwrap(), "const a = 1;\n");
    assert!(!project.history_file().exists());

    let applied = answer(&connection, Query::Apply { plan: shown.id });
    let expected = Applied {
        title: "Rename a to b".to_owned(),
        files: 1,
        moved: None,
    };
    assert_eq!(applied, Response::Applied(expected));
    assert_eq!(fs::read_to_string(&file).unwrap(), "const b = 1;\n");
    // The next question already has to see the new code.
    let change = FileChange {
        file: file.clone(),
        kind: ChangeKind::Changed,
    };
    assert!(changes.lock().unwrap().contains(&change));

    let undo = plan(&connection, Query::Undo);
    assert_eq!(undo.title, "Undo rename a to b");
    assert_eq!(fs::read_to_string(&file).unwrap(), "const b = 1;\n");
    answer(&connection, Query::Apply { plan: undo.id });
    assert_eq!(fs::read_to_string(&file).unwrap(), "const a = 1;\n");
    let nothing = refusal(answer(&connection, Query::Undo));
    assert_eq!(nothing, "There is no refactoring to undo");
}

#[test]
fn a_plan_is_written_only_once() {
    let (_project, file, connection) = started(FakeEngine::default());
    let id = plan(&connection, rename(&file)).id;
    answer(&connection, Query::Apply { plan: id });
    for plan in [id, id + 1] {
        let reason = refusal(answer(&connection, Query::Apply { plan }));
        assert_eq!(reason, "This preview is too old. Start again");
    }
}

#[test]
fn an_undo_survives_the_daemon() {
    let (project, file, connection) = started(FakeEngine::default());
    let plan_id = plan(&connection, rename(&file)).id;
    answer(&connection, Query::Apply { plan: plan_id });
    connection.client.send(ClientMessage::Shutdown);
    while project.endpoint.socket.exists() {
        thread::sleep(Duration::from_millis(5));
    }
    drop(connection);
    project.serve(FakeEngine::default(), LONG);
    let connection = project.connect();
    connection.wait_until_ready();
    let undo = plan(&connection, Query::Undo);
    answer(&connection, Query::Apply { plan: undo.id });
    assert_eq!(fs::read_to_string(&file).unwrap(), "const a = 1;\n");
}
