use std::io::{Read, Write};
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver};
use std::thread;

use knockon_protocol::{ClientMessage, FrameDecoder, PROTOCOL_VERSION, ServerMessage, encode};

use crate::queries::Queries;
use crate::state::Shared;

pub fn start(stream: UnixStream, shared: Arc<Shared>, root: PathBuf) {
    thread::spawn(move || {
        if let Err(error) = run(stream, &shared, root) {
            eprintln!("client disconnected: {error}");
        }
    });
}

fn run(stream: UnixStream, shared: &Arc<Shared>, root: PathBuf) -> std::io::Result<()> {
    let mut incoming = Incoming {
        stream: stream.try_clone()?,
        decoder: FrameDecoder::default(),
    };
    let (outgoing, queued) = mpsc::channel();

    let Some(ClientMessage::Hello { version, .. }) = incoming.next()? else {
        return Ok(());
    };
    if !PROTOCOL_VERSION.accepts(version) {
        let reason = "this daemon speaks a different protocol version".to_owned();
        return write(
            &stream,
            &ServerMessage::Rejected {
                version: PROTOCOL_VERSION,
                reason,
            },
        );
    }
    write(
        &stream,
        &ServerMessage::Welcome {
            version: PROTOCOL_VERSION,
            pid: std::process::id(),
            root,
        },
    )?;

    let id = shared.join(version, stream.try_clone()?, outgoing.clone());
    thread::spawn(move || write_queued(&stream, &queued));
    let queries = Queries::new(Arc::clone(shared), outgoing);
    let result = answer(&mut incoming, &queries, shared);
    queries.cancel_all();
    shared.leave(id);
    result
}

fn answer(incoming: &mut Incoming, queries: &Queries, shared: &Shared) -> std::io::Result<()> {
    while let Some(message) = incoming.next()? {
        match message {
            ClientMessage::Request { id, query } => queries.start(id, query),
            ClientMessage::Cancel { id } => queries.cancel(id),
            ClientMessage::Shutdown => shared.stop(),
            ClientMessage::Hello { .. } => {}
        }
    }
    Ok(())
}

fn write_queued(stream: &UnixStream, queued: &Receiver<ServerMessage>) {
    for message in queued {
        if write(stream, &message).is_err() {
            return;
        }
    }
}

fn write(mut stream: &UnixStream, message: &ServerMessage) -> std::io::Result<()> {
    stream.write_all(&encode(message).map_err(std::io::Error::other)?)
}

struct Incoming {
    stream: UnixStream,
    decoder: FrameDecoder,
}

impl Incoming {
    fn next(&mut self) -> std::io::Result<Option<ClientMessage>> {
        let mut buffer = [0; 8 * 1024];
        loop {
            if let Some(message) = self.decoder.decode().map_err(std::io::Error::other)? {
                return Ok(Some(message));
            }
            let read = self.stream.read(&mut buffer)?;
            if read == 0 {
                return Ok(None);
            }
            self.decoder.push(&buffer[..read]);
        }
    }
}
