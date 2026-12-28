use std::io::{Read, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use knockon_client::ClientEvent;
use knockon_daemon::{Options, serve};
use knockon_protocol::{
    ClientMessage, FrameDecoder, IndexState, PROTOCOL_VERSION, ProtocolVersion, Query, Response,
    ServerMessage, encode,
};

use crate::support::{Connection, FakeEngine, Project};

const OLD: ProtocolVersion = ProtocolVersion { major: 1, minor: 1 };

/// Speaks version 1.1 until it is told to stop. Returns whether that happened.
fn old_daemon(project: &Project, clients: u32) -> JoinHandle<bool> {
    let directory = project.endpoint.directory.clone();
    knockon_daemon::create_private_directory(&directory).unwrap();
    let listener = UnixListener::bind(&project.endpoint.socket).unwrap();
    let (root, socket) = (project.root.clone(), project.endpoint.socket.clone());
    thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let send = |mut stream: &UnixStream, message: &ServerMessage| {
            stream.write_all(&encode(message).unwrap()).unwrap();
        };
        let mut decoder = FrameDecoder::default();
        let mut buffer = [0; 4096];
        loop {
            let read = stream.read(&mut buffer).unwrap_or(0);
            if read == 0 {
                return false;
            }
            decoder.push(&buffer[..read]);
            while let Some(message) = decoder.decode().unwrap() {
                match message {
                    ClientMessage::Hello { .. } => {
                        let (version, pid, root) = (OLD, 1, root.clone());
                        send(&stream, &ServerMessage::Welcome { version, pid, root });
                        let state = IndexState::Starting;
                        send(&stream, &ServerMessage::Index { state });
                    }
                    ClientMessage::Request { id, query } => {
                        assert_eq!(query, Query::Status);
                        let index = IndexState::Starting;
                        let response = Response::Status { index, clients };
                        send(&stream, &ServerMessage::Response { id, response });
                    }
                    ClientMessage::Shutdown => {
                        std::fs::remove_file(&socket).unwrap();
                        return true;
                    }
                    ClientMessage::Cancel { .. } => {}
                }
            }
        }
    })
}

fn version(connection: &Connection) -> ProtocolVersion {
    connection.wait_for(|event| match event {
        ClientEvent::Connected { version, .. } => Some(version),
        ClientEvent::Disconnected { reason } => panic!("{reason}"),
        ClientEvent::Message(_) => None,
    })
}

#[test]
fn an_older_daemon_that_nobody_else_uses_is_replaced() {
    let project = Project::new();
    let old = old_daemon(&project, 1);
    let launches = Arc::new(AtomicU32::new(0));
    let (root, endpoint, trust_file, history_file) = (
        project.root.clone(),
        project.endpoint.clone(),
        project.trust_file(),
        project.history_file(),
    );
    let counter = Arc::clone(&launches);
    let connection = project.connect_or_launch(Box::new(move || {
        counter.fetch_add(1, Ordering::Relaxed);
        let options = Options {
            root: root.clone(),
            endpoint: endpoint.clone(),
            idle_timeout: Duration::from_secs(60),
            trust_file: trust_file.clone(),
            history_file: history_file.clone(),
        };
        thread::spawn(|| serve(options, |_| Ok(Arc::new(FakeEngine::default()) as _)));
        Ok(())
    }));

    assert_eq!(version(&connection), PROTOCOL_VERSION);
    connection.wait_until_ready();
    assert!(old.join().unwrap());
    assert_eq!(launches.load(Ordering::Relaxed), 1);
}

#[test]
fn an_older_daemon_that_another_window_uses_stays() {
    let project = Project::new();
    let old = old_daemon(&project, 2);
    let connection = project.connect();
    assert_eq!(version(&connection), OLD);
    drop(connection);
    assert!(!old.join().unwrap());
}
