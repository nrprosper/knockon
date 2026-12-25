#![allow(clippy::unwrap_used)]

mod refactors;
mod replace;
mod support;

use std::fs::{self, File};
use std::io::{Read, Write};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::UnixStream;
use std::process::Command;
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use knockon_client::ClientEvent;
use knockon_daemon::{Exit, Options, serve};
use knockon_engine::ChangeKind;
use knockon_git::Repository;
use knockon_protocol::{
    ClientMessage, ErrorKind, FrameDecoder, ImpactPage, ImpactScope, ProtocolVersion, Query,
    Response, ServerMessage, encode,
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
fn waits_for_a_daemon_that_is_just_stopping() {
    let project = Project::new();
    fs::create_dir_all(&project.endpoint.directory).unwrap();
    let private = fs::Permissions::from_mode(0o700);
    fs::set_permissions(&project.endpoint.directory, private).unwrap();
    // Its socket is gone already, but its lock isn't.
    let lock = File::create(&project.endpoint.lock).unwrap();
    lock.lock().unwrap();
    project.serve(FakeEngine::default(), LONG);
    thread::sleep(Duration::from_millis(100));
    drop(lock);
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
        trust_file: project.trust_file(),
        history_file: project.history_file(),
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
fn an_answer_can_wait_for_the_latest_edit() {
    let project = Project::new();
    let engine = FakeEngine::default();
    let changes = engine.changes.clone();
    let server = project.serve(engine, LONG);
    let connection = project.connect();
    connection.wait_until_ready();
    for id in 0..40 {
        let file = project.root.join(format!("{id}.ts"));
        std::fs::write(&file, "1").unwrap();
        connection.client.send(ask(id, Query::Sync));
        assert_eq!(connection.response(), (id, Response::Synced));
        let changes = changes.lock().unwrap();
        assert!(changes.iter().any(|change| change.file == file), "{id}");
    }
    connection.client.send(ClientMessage::Shutdown);
    server.join().unwrap();
    let left = std::fs::read_dir(&project.endpoint.directory).unwrap();
    let left: Vec<_> = left.map(|entry| entry.unwrap().file_name()).collect();
    assert!(
        left.iter()
            .all(|name| !name.to_string_lossy().contains("edits"))
    );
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

fn ask(id: u64, query: Query) -> ClientMessage {
    ClientMessage::Request { id, query }
}

#[test]
fn checks_files_one_by_one_and_says_how_far_it_is() {
    let project = Project::new();
    project.serve(FakeEngine::default(), LONG);
    let connection = project.connect();
    connection.wait_until_ready();
    let files = vec!["/a.ts".into(), "/b.ts".into()];
    connection.client.send(ask(1, Query::Problems { files }));
    for (checked, last) in [(1, false), (2, true)] {
        let (1, Response::Problems(page)) = connection.response() else {
            panic!("unexpected answer")
        };
        assert_eq!(page.problems.len(), 1);
        assert_eq!((page.checked, page.total, page.last), (checked, 2, last));
    }

    let files = Vec::new();
    connection.client.send(ask(2, Query::Problems { files }));
    let (2, Response::Problems(page)) = connection.response() else {
        panic!("unexpected answer")
    };
    assert!(page.last);
}

#[test]
fn the_projects_own_typescript_runs_only_when_the_user_allows_it() {
    let project = Project::new();
    project.serve(FakeEngine::default(), LONG);
    let connection = project.connect();
    connection.wait_until_ready();
    let files = || vec!["/a.ts".into()];
    let answer = |id, query| {
        connection.client.send(ask(id, query));
        connection.response().1
    };
    let is_refused = |response| matches!(response, Response::Failed(failure) if failure.error == ErrorKind::NotAllowed);
    let trust = |is_allowed| Response::Trust {
        typescript: Some("5.9.3".to_owned()),
        is_allowed,
    };

    assert!(is_refused(answer(1, Query::Confirm { files: files() })));
    assert_eq!(answer(2, Query::Trust), trust(None));
    let refuse = Query::SetTrust { is_allowed: false };
    assert_eq!(answer(3, refuse), trust(Some(false)));
    assert!(is_refused(answer(4, Query::Confirm { files: files() })));

    let allow = Query::SetTrust { is_allowed: true };
    assert_eq!(answer(5, allow), trust(Some(true)));
    let Response::Confirmed(confirmed) = answer(6, Query::Confirm { files: files() }) else {
        panic!("unexpected answer")
    };
    assert_eq!(confirmed.files, files());
    assert_eq!(
        std::fs::read_to_string(project.trust_file()).unwrap(),
        "allowed\n"
    );
}

#[test]
fn a_query_from_the_future_gets_an_answer() {
    let project = Project::new();
    project.serve(FakeEngine::default(), LONG);
    project.connect().wait_until_ready();
    let mut stream = UnixStream::connect(&project.endpoint.socket).unwrap();
    let hello = r#"{"type":"hello","version":{"major":1,"minor":99},"client":"new"}"#;
    let query = r#"{"type":"request","id":4,"query":{"kind":"timeTravel","year":1985}}"#;
    for text in [hello, query] {
        let length = u32::try_from(text.len()).unwrap();
        stream.write_all(&length.to_be_bytes()).unwrap();
        stream.write_all(text.as_bytes()).unwrap();
    }
    stream.set_read_timeout(Some(WAIT)).unwrap();
    let mut decoder = FrameDecoder::default();
    let mut buffer = [0; 4096];
    loop {
        if let Some(message) = decoder.decode::<ServerMessage>().unwrap() {
            if let ServerMessage::Response { id, response } = message {
                assert_eq!(id, 4);
                assert!(matches!(response, Response::Failed(_)));
                return;
            }
            continue;
        }
        let read = stream.read(&mut buffer).unwrap();
        assert!(read > 0, "the daemon hung up");
        decoder.push(&buffer[..read]);
    }
}

#[test]
fn edits_are_compared_with_git() {
    let project = Project::new();
    project.serve(FakeEngine::default(), LONG);
    let connection = project.connect();
    connection.wait_until_ready();
    let scope = ImpactScope::Uncommitted;
    connection.client.send(ask(1, Query::Impact { scope }));
    let Response::Failed(failure) = connection.response().1 else {
        panic!("this folder has no history")
    };
    let message = failure.message;
    assert!(message.contains("not a git repository"), "{message}");

    let init = Command::new("git")
        .args(["init", "--quiet"])
        .arg(&project.root)
        .status();
    assert!(init.unwrap().success());
    std::fs::write(project.root.join("a.ts"), "export const a: string = 1;\n").unwrap();
    std::fs::write(project.root.join("notes.md"), "Hi\n").unwrap();
    connection.client.send(ask(2, Query::Impact { scope }));
    let mut pages = Vec::new();
    while pages.last().is_none_or(|page: &ImpactPage| !page.last) {
        let Response::Impact(page) = connection.response().1 else {
            panic!("unexpected answer")
        };
        pages.push(*page);
    }
    assert_eq!((pages[0].base.as_str(), pages[0].skipped), ("nothing", 1));
    let problems: usize = pages.iter().map(|page| page.problems.len()).sum();
    assert_eq!(problems, 1);
}
