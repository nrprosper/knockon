use std::io::{Read, Write};
use std::os::unix::fs::DirBuilderExt;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::Path;
use std::time::Duration;
use std::{io, thread};

use knockon_protocol::{Endpoint, IndexState, PROTOCOL_VERSION, ServerMessage, encode};

#[derive(Clone, Copy, Debug)]
pub enum Behaviour {
    Quiet,
    Floods,
    Hangs,
    Crashes,
    AnswersSlowly,
}

pub fn start(endpoint: &Endpoint, root: &Path, behaviour: Behaviour) -> io::Result<()> {
    std::fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(&endpoint.directory)?;
    let listener = UnixListener::bind(&endpoint.socket)?;
    let root = root.to_owned();
    thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let _ = serve(stream, &root, behaviour);
        }
    });
    Ok(())
}

fn serve(mut stream: UnixStream, root: &Path, behaviour: Behaviour) -> io::Result<()> {
    stream.read_exact(&mut [0])?;
    if matches!(behaviour, Behaviour::Hangs) {
        thread::sleep(Duration::from_secs(3600));
    }
    let welcome = ServerMessage::Welcome {
        version: PROTOCOL_VERSION,
        pid: std::process::id(),
        root: root.to_owned(),
    };
    send(&mut stream, &welcome)?;
    match behaviour {
        Behaviour::Quiet => {
            send(&mut stream, &index(1))?;
            thread::sleep(Duration::from_secs(3600));
        }
        Behaviour::Floods => {
            for done in 0.. {
                send(&mut stream, &index(done))?;
            }
        }
        Behaviour::AnswersSlowly => {
            for byte in encode(&index(1)).map_err(io::Error::other)?.iter().cycle() {
                stream.write_all(&[*byte])?;
                thread::sleep(Duration::from_millis(20));
            }
        }
        Behaviour::Hangs | Behaviour::Crashes => {}
    }
    Ok(())
}

fn index(done: u32) -> ServerMessage {
    ServerMessage::Index {
        state: IndexState::Indexing {
            done,
            total: u32::MAX,
        },
    }
}

fn send(stream: &mut UnixStream, message: &ServerMessage) -> io::Result<()> {
    stream.write_all(&encode(message).map_err(io::Error::other)?)
}
