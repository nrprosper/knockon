use std::io::{self, Read, Write};
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread;
use std::time::{Duration, Instant};

use knockon_protocol::{
    ClientMessage, Endpoint, FrameDecoder, PROTOCOL_VERSION, ProtocolVersion, Query, Response,
    ServerMessage, encode,
};

const START_TIMEOUT: Duration = Duration::from_secs(5);
const LAUNCH_AGAIN: Duration = Duration::from_secs(1);
const RETRY_EVERY: Duration = Duration::from_millis(10);
const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(5);

pub type LaunchDaemon = Box<dyn Fn() -> io::Result<()> + Send>;

#[derive(Debug)]
pub enum ClientEvent {
    Connected {
        root: PathBuf,
        pid: u32,
        version: ProtocolVersion,
    },
    Message(ServerMessage),
    Disconnected {
        reason: String,
    },
}

/// A handle that never blocks. All socket work happens on background threads.
pub struct Client {
    outgoing: Sender<ClientMessage>,
}

impl Client {
    pub fn start(
        endpoint: Endpoint,
        name: &str,
        launch: LaunchDaemon,
        on_event: impl Fn(ClientEvent) + Send + 'static,
    ) -> Self {
        let (outgoing, queued) = mpsc::channel();
        let name = name.to_owned();
        thread::spawn(move || {
            let reason = match run(&endpoint, name, &launch, queued, &on_event) {
                Ok(()) => "the daemon closed the connection".to_owned(),
                Err(error) => error.to_string(),
            };
            on_event(ClientEvent::Disconnected { reason });
        });
        Self { outgoing }
    }

    /// Queues a message. It is dropped if the daemon is gone, which the events report.
    pub fn send(&self, message: ClientMessage) {
        let _ = self.outgoing.send(message);
    }
}

fn run(
    endpoint: &Endpoint,
    client: String,
    launch: &LaunchDaemon,
    queued: Receiver<ClientMessage>,
    on_event: &impl Fn(ClientEvent),
) -> io::Result<()> {
    let mut greeted = greet(endpoint, &client, launch)?;
    if greeted.version.minor < PROTOCOL_VERSION.minor && greeted.stop_if_alone()? {
        greeted = greet(endpoint, &client, launch)?;
    }
    let Greeted {
        stream,
        mut incoming,
        version,
        pid,
        root,
    } = greeted;
    on_event(ClientEvent::Connected { root, pid, version });
    stream.set_read_timeout(None)?;

    thread::spawn(move || write_queued(stream, &queued));
    while let Some(message) = incoming.next()? {
        on_event(ClientEvent::Message(message));
    }
    Ok(())
}

/// A daemon that answered the handshake.
struct Greeted {
    stream: UnixStream,
    incoming: Incoming,
    version: ProtocolVersion,
    pid: u32,
    root: PathBuf,
}

fn greet(endpoint: &Endpoint, client: &str, launch: &LaunchDaemon) -> io::Result<Greeted> {
    let mut stream = connect(endpoint, launch)?;
    stream.write_all(&frame(&ClientMessage::Hello {
        version: PROTOCOL_VERSION,
        client: client.to_owned(),
    })?)?;
    let mut incoming = Incoming::new(stream.try_clone()?);
    stream.set_read_timeout(Some(HANDSHAKE_TIMEOUT))?;
    match incoming.next()? {
        Some(ServerMessage::Welcome { version, pid, root }) => Ok(Greeted {
            stream,
            incoming,
            version,
            pid,
            root,
        }),
        Some(ServerMessage::Rejected { version, reason }) => {
            let message = format!("{reason} (daemon {version}, client {PROTOCOL_VERSION})");
            Err(io::Error::other(message))
        }
        _ => Err(io::Error::other("the daemon did not answer the handshake")),
    }
}

impl Greeted {
    /// After an update the old daemon may still run. It is replaced unless another window needs it.
    fn stop_if_alone(&mut self) -> io::Result<bool> {
        let query = Query::Status;
        self.stream
            .write_all(&frame(&ClientMessage::Request { id: 0, query })?)?;
        let clients = loop {
            match self.incoming.next()? {
                Some(ServerMessage::Response {
                    response: Response::Status { clients, .. },
                    ..
                }) => break clients,
                Some(_) => {}
                None => return Ok(true),
            }
        };
        if clients > 1 {
            return Ok(false);
        }
        self.stream.write_all(&frame(&ClientMessage::Shutdown)?)?;
        while self.incoming.next()?.is_some() {}
        Ok(true)
    }
}

fn write_queued(mut stream: UnixStream, queued: &Receiver<ClientMessage>) {
    for message in queued {
        let Ok(bytes) = frame(&message) else { continue };
        if stream.write_all(&bytes).is_err() {
            return;
        }
    }
    let _ = stream.shutdown(std::net::Shutdown::Both);
}

fn connect(endpoint: &Endpoint, launch: &LaunchDaemon) -> io::Result<UnixStream> {
    if let Ok(stream) = UnixStream::connect(&endpoint.socket) {
        return Ok(stream);
    }
    launch()?;
    let deadline = Instant::now() + START_TIMEOUT;
    let mut launched = Instant::now();
    loop {
        match UnixStream::connect(&endpoint.socket) {
            Ok(stream) => return Ok(stream),
            Err(_) if Instant::now() < deadline => {
                thread::sleep(RETRY_EVERY);
                // A daemon that is just stopping still holds the lock, and the new one gave up.
                if launched.elapsed() >= LAUNCH_AGAIN {
                    launch()?;
                    launched = Instant::now();
                }
            }
            Err(error) => {
                let log = endpoint.log.display();
                return Err(io::Error::new(
                    error.kind(),
                    format!("the daemon did not start, see {log}"),
                ));
            }
        }
    }
}

fn frame(message: &ClientMessage) -> io::Result<Vec<u8>> {
    encode(message).map_err(io::Error::other)
}

struct Incoming {
    stream: UnixStream,
    decoder: FrameDecoder,
    buffer: Vec<u8>,
}

impl Incoming {
    fn new(stream: UnixStream) -> Self {
        Self {
            stream,
            decoder: FrameDecoder::default(),
            buffer: vec![0; 64 * 1024],
        }
    }

    fn next(&mut self) -> io::Result<Option<ServerMessage>> {
        loop {
            if let Some(message) = self.decoder.decode().map_err(io::Error::other)? {
                return Ok(Some(message));
            }
            let read = self.stream.read(&mut self.buffer)?;
            if read == 0 {
                return Ok(None);
            }
            self.decoder.push(&self.buffer[..read]);
        }
    }
}
