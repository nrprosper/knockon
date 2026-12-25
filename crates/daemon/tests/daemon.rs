#![allow(clippy::unwrap_used)]

mod support;

use std::io::{Read, Write};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::UnixStream;
use std::process::Command;
use std::sync::Arc;
use std::time::{Duration, Instant};

use knockon_client::ClientEvent;
use knockon_daemon::{Exit, Options, serve};
use knockon_engine::ChangeKind;
use knockon_git::Repository;
use knockon_protocol::{
    ClientMessage, ErrorKind, FrameDecoder, ProtocolVersion, Query, Response, ServerMessage, encode,
};
use support::{FakeEngine, Project, WAIT};

const LONG: Duration = Duration::from_secs(60);

fn usages(id: u64, line: u32) -> ClientMessage {
    ClientMessage::Request {
        id,
        query: Query::Usages {
            file: "/a.ts".into(),
            line,
            column: 1,
        },
    }
}

#[test]
fn streams_a_long_answer_in_pages() {
    let project = Project::new();
    project.serve(
        FakeEngine {
            usages: 450,
            ..Default::default()
        },
        LONG,
    );
    let connection = project.connect();
    connection.wait_until_ready();
    connection.client.send(usages(1, 1));

    let mut sizes = Vec::new();
    loop {
        let (1, Response::Usages(page)) = connection.response() else {
            panic!("unexpected answer")
        };
        assert_eq!(page.total, 450);
        sizes.push(page.locations.len());
        if page.last {
            break;
        }
    }
    assert_eq!(sizes, [200, 200, 50]);
}

#[test]
fn a_symbol_without_usages_still_gets_an_answer() {
    let project = Project::new();
    project.serve(FakeEngine::default(), LONG);
    let connection = project.connect();
    connection.wait_until_ready();
    connection.client.send(usages(1, 1));

    let (_, Response::Usages(page)) = connection.response() else {
        panic!("unexpected answer")
    };
    assert!(page.last && page.locations.is_empty());
}

#[test]
fn cancelling_one_query_leaves_the_others_alone() {
    let project = Project::new();
    project.serve(
        FakeEngine {
            usages: 1,
            waits_for_cancel: true,
            ..Default::default()
        },
        LONG,
    );
    let connection = project.connect();
    connection.wait_until_ready();
    connection.client.send(usages(1, 1));
    connection.client.send(usages(2, 2));

    assert!(matches!(connection.response(), (2, Response::Usages(_))));
    connection.client.send(ClientMessage::Cancel { id: 1 });
    let (1, Response::Failed(failure)) = connection.response() else {
        panic!("expected a failure")
    };
    assert_eq!(failure.error, ErrorKind::Cancelled);
}

#[test]
fn serves_two_clients_at_once() {
    let project = Project::new();
    project.serve(
        FakeEngine {
            usages: 1,
            ..Default::default()
        },
        LONG,
    );
    let (first, second) = (project.connect(), project.connect());
    first.wait_until_ready();
    second.wait_until_ready();

    first.client.send(ClientMessage::Request {
        id: 5,
        query: Query::Status,
    });
    assert!(matches!(
        first.response(),
        (5, Response::Status { clients: 2, .. })
    ));
}

#[test]
fn only_one_daemon_serves_a_project() {
    let project = Project::new();
    project.serve(FakeEngine::default(), LONG);
    project.connect().wait_until_ready();

    let started = Instant::now();
    assert_eq!(
        project.serve(FakeEngine::default(), LONG).join().unwrap(),
        Exit::AlreadyRunning
    );
    assert!(started.elapsed() < WAIT);
    project.connect().wait_until_ready();
}

#[test]
fn replaces_the_socket_of_a_killed_daemon() {
    let project = Project::new();
    std::fs::create_dir_all(&project.endpoint.directory).unwrap();
    std::fs::set_permissions(
        &project.endpoint.directory,
        PermissionsExt::from_mode(0o700),
    )
    .unwrap();
    drop(std::os::unix::net::UnixListener::bind(&project.endpoint.socket).unwrap());
    assert!(project.endpoint.socket.exists());

    project.serve(FakeEngine::default(), LONG);
    project.connect().wait_until_ready();
}

#[test]
fn refuses_a_directory_others_can_open() {
    let project = Project::new();
    std::fs::create_dir_all(&project.endpoint.directory).unwrap();
    std::fs::set_permissions(
        &project.endpoint.directory,
        PermissionsExt::from_mode(0o755),
    )
    .unwrap();

    assert!(project.serve(FakeEngine::default(), LONG).join().is_err());
}

#[test]
fn exits_when_idle_and_removes_its_socket() {
    let project = Project::new();
    let daemon = project.serve(FakeEngine::default(), Duration::from_millis(150));
    let connection = project.connect();
    connection.wait_until_ready();
    std::thread::sleep(Duration::from_millis(300));
    assert!(
        !daemon.is_finished(),
        "a connected client keeps the daemon alive"
    );

    drop(connection);
    assert_eq!(daemon.join().unwrap(), Exit::Idle);
    assert!(!project.endpoint.socket.exists());
}

#[test]
fn stops_when_asked() {
    let project = Project::new();
    let daemon = project.serve(FakeEngine::default(), LONG);
    let connection = project.connect();
    connection.wait_until_ready();
    connection.client.send(ClientMessage::Shutdown);

    assert_eq!(daemon.join().unwrap(), Exit::Requested);
    connection.wait_for(|event| matches!(event, ClientEvent::Disconnected { .. }).then_some(()));
}

#[test]
fn rejects_another_major_version_with_a_reason() {
    let project = Project::new();
    project.serve(FakeEngine::default(), LONG);
    project.connect().wait_until_ready();

    let mut stream = UnixStream::connect(&project.endpoint.socket).unwrap();
    let version = ProtocolVersion {
        major: 99,
        minor: 0,
    };
    let hello = ClientMessage::Hello {
        version,
        client: "future".to_owned(),
    };
    stream.write_all(&encode(&hello).unwrap()).unwrap();
    let mut answer = Vec::new();
    stream.read_to_end(&mut answer).unwrap();
    let mut decoder = FrameDecoder::default();
    decoder.push(&answer);

    assert!(matches!(
        decoder.decode().unwrap(),
        Some(ServerMessage::Rejected { .. })
    ));
}

#[test]
fn reports_changed_files_but_not_dependencies() {
    let project = Project::new();
    std::fs::create_dir_all(project.root.join("node_modules/lib")).unwrap();
    std::fs::write(project.root.join("a.ts"), "1").unwrap();
    let engine = FakeEngine::default();
    let changes = engine.changes.clone();
    project.serve(engine, LONG);
    project.connect().wait_until_ready();

    std::fs::write(project.root.join("node_modules/lib/x.ts"), "1").unwrap();
    std::fs::write(project.root.join("notes.md"), "1").unwrap();
    std::fs::write(project.root.join("a.ts"), "2").unwrap();
    std::fs::create_dir(project.root.join("new")).unwrap();
    std::fs::write(project.root.join("new/b.ts"), "1").unwrap();

    let deadline = Instant::now() + WAIT;
    while changes.lock().unwrap().len() < 2 && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(5));
    }
    let mut seen: Vec<_> = changes
        .lock()
        .unwrap()
        .iter()
        .map(|change| {
            (
                change.file.strip_prefix(&project.root).unwrap().to_owned(),
                change.kind,
            )
        })
        .collect();
    seen.sort_by(|a, b| a.0.cmp(&b.0));
    seen.dedup_by(|a, b| a.0 == b.0);
    assert_eq!(
        seen,
        [
            ("a.ts".into(), ChangeKind::Changed),
            ("new/b.ts".into(), ChangeKind::Created)
        ]
    );
}

#[test]
fn announces_changes_to_files_and_git_but_not_to_dependencies() {
    let project = Project::new();
    let git = |arguments: &[&str]| {
        let status = Command::new("git")
            .arg("-C")
            .arg(&project.root)
            .args(["-c", "user.name=Ada", "-c", "user.email=ada@example.com"])
            .args(arguments)
            .status();
        assert!(status.unwrap().success());
    };
    git(&["init", "--quiet"]);
    std::fs::create_dir_all(project.root.join("node_modules/lib")).unwrap();
    project.serve(FakeEngine::default(), LONG);
    let connection = project.connect();
    connection.wait_until_ready();

    let is_announced = || {
        let deadline = Instant::now() + Duration::from_millis(600);
        let mut heard = false;
        while let Ok(event) = connection
            .events
            .recv_timeout(deadline.saturating_duration_since(Instant::now()))
        {
            heard |= matches!(event, ClientEvent::Message(ServerMessage::WorkspaceChanged));
        }
        heard
    };
    std::fs::write(project.root.join("node_modules/lib/x.ts"), "1").unwrap();
    assert!(!is_announced(), "dependencies");
    std::fs::write(project.root.join("notes.md"), "1").unwrap();
    assert!(is_announced(), "a file that isn't code");
    git(&["add", "notes.md"]);
    assert!(is_announced(), "staging");
    git(&["branch", "--quiet", "-m", "renamed"]);
    assert!(is_announced(), "renaming the branch");
    Repository::new(project.root.clone()).status().unwrap();
    assert!(!is_announced(), "looking, which would refresh forever");
}

#[test]
fn an_edit_made_while_indexing_reaches_the_engine() {
    let project = Project::new();
    std::fs::write(project.root.join("a.ts"), "1").unwrap();
    let engine = FakeEngine::default();
    let changes = engine.changes.clone();
    let file = project.root.join("a.ts");
    let options = Options {
        root: project.root.clone(),
        endpoint: project.endpoint.clone(),
        idle_timeout: LONG,
    };
    std::thread::spawn(move || {
        serve(options, move |_| {
            std::fs::write(file, "2").unwrap();
            std::thread::sleep(Duration::from_millis(200));
            Ok(Arc::new(engine) as _)
        })
    });
    let deadline = Instant::now() + WAIT;
    while changes.lock().unwrap().is_empty() && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(changes.lock().unwrap().len(), 1);
}

#[test]
fn an_older_client_only_hears_what_it_knows() {
    let project = Project::new();
    project.serve(FakeEngine::default(), LONG);
    project.connect().wait_until_ready();

    let mut stream = UnixStream::connect(&project.endpoint.socket).unwrap();
    let version = ProtocolVersion { major: 1, minor: 0 };
    let client = "0.1.0".to_owned();
    let hello = ClientMessage::Hello { version, client };
    stream.write_all(&encode(&hello).unwrap()).unwrap();
    std::thread::sleep(Duration::from_millis(100));
    let newer = project.connect();
    newer.wait_until_ready();
    std::fs::write(project.root.join("a.ts"), "1").unwrap();
    newer.wait_for(|event| {
        matches!(event, ClientEvent::Message(ServerMessage::WorkspaceChanged)).then_some(())
    });

    let wait = Some(Duration::from_millis(300));
    stream.set_read_timeout(wait).unwrap();
    let mut heard = Vec::new();
    let _ = stream.read_to_end(&mut heard);
    let heard = String::from_utf8_lossy(&heard);
    assert!(heard.contains("welcome") && heard.contains("ready"));
    assert!(!heard.contains("workspaceChanged"));
}
