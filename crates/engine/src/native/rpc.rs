use std::collections::HashMap;
use std::io::{self, BufRead, BufReader, Read, Write};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::Duration;

use serde_json::{Value, json};

use crate::{Cancel, EngineError};

const CANCEL_CHECK: Duration = Duration::from_millis(10);

type Reply = Result<Value, EngineError>;
type Waiting = Arc<Mutex<Option<HashMap<u64, Sender<Reply>>>>>;
type Output = Arc<Mutex<Box<dyn Write + Send>>>;

/// JSON-RPC with `Content-Length` headers, as language servers speak it.
pub struct Rpc {
    output: Output,
    waiting: Waiting,
    next_id: AtomicU64,
}

impl Rpc {
    pub fn new(input: impl Read + Send + 'static, output: impl Write + Send + 'static) -> Self {
        let output: Output = Arc::new(Mutex::new(Box::new(output)));
        let waiting: Waiting = Arc::new(Mutex::new(Some(HashMap::new())));
        let (answers, replies) = (Arc::clone(&output), Arc::clone(&waiting));
        thread::spawn(move || {
            let _ = read_messages(BufReader::new(input), &answers, &replies);
            // Dropping the senders wakes every caller that still waits.
            lock(&replies).take();
        });
        Self {
            output,
            waiting,
            next_id: AtomicU64::new(1),
        }
    }

    pub fn request(&self, method: &str, params: &Value, cancel: &Cancel) -> Reply {
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        let (sender, receiver) = mpsc::channel();
        lock(&self.waiting)
            .as_mut()
            .ok_or(EngineError::Stopped)?
            .insert(id, sender);
        self.send(&json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params }))?;

        loop {
            match receiver.recv_timeout(CANCEL_CHECK) {
                Ok(reply) => return reply,
                Err(RecvTimeoutError::Disconnected) => return Err(EngineError::Stopped),
                Err(RecvTimeoutError::Timeout) if cancel.is_cancelled() => {
                    if let Some(waiting) = lock(&self.waiting).as_mut() {
                        waiting.remove(&id);
                    }
                    self.notify("$/cancelRequest", &json!({ "id": id }))?;
                    return Err(EngineError::Cancelled);
                }
                Err(RecvTimeoutError::Timeout) => {}
            }
        }
    }

    pub fn notify(&self, method: &str, params: &Value) -> Result<(), EngineError> {
        self.send(&json!({ "jsonrpc": "2.0", "method": method, "params": params }))
    }

    fn send(&self, message: &Value) -> Result<(), EngineError> {
        write_message(&self.output, message).map_err(|_| EngineError::Stopped)
    }
}

fn read_messages(mut input: impl BufRead, output: &Output, waiting: &Waiting) -> io::Result<()> {
    while let Some(mut message) = read_message(&mut input)? {
        if let Some(method) = message.get("method").and_then(Value::as_str) {
            if let Some(id) = message.get("id") {
                let result = answer(method, &message["params"]);
                write_message(
                    output,
                    &json!({ "jsonrpc": "2.0", "id": id, "result": result }),
                )?;
            }
            continue;
        }
        let Some(id) = message["id"].as_u64() else {
            continue;
        };
        let Some(caller) = lock(waiting)
            .as_mut()
            .and_then(|callers| callers.remove(&id))
        else {
            continue;
        };
        let reply = match message["error"]["message"].as_str() {
            Some(error) => Err(EngineError::Reported(error.to_owned())),
            None => Ok(message["result"].take()),
        };
        let _ = caller.send(reply);
    }
    Ok(())
}

// The server asks for editor settings, and null means its own defaults.
fn answer(method: &str, params: &Value) -> Value {
    match method {
        "workspace/configuration" => {
            let items = params["items"].as_array().map_or(0, Vec::len);
            Value::Array(vec![Value::Null; items])
        }
        _ => Value::Null,
    }
}

fn read_message(input: &mut impl BufRead) -> io::Result<Option<Value>> {
    let mut length = None;
    loop {
        let mut line = String::new();
        if input.read_line(&mut line)? == 0 {
            return Ok(None);
        }
        let line = line.trim_end();
        if line.is_empty() {
            break;
        }
        if let Some((name, value)) = line.split_once(':')
            && name.eq_ignore_ascii_case("content-length")
        {
            length = value.trim().parse().ok();
        }
    }
    let length = length.ok_or_else(|| io::Error::other("message without a length"))?;
    let mut body = vec![0; length];
    input.read_exact(&mut body)?;
    serde_json::from_slice(&body)
        .map(Some)
        .map_err(io::Error::other)
}

fn write_message(output: &Output, message: &Value) -> io::Result<()> {
    let body = message.to_string();
    let mut output = lock(output);
    write!(output, "Content-Length: {}\r\n\r\n{body}", body.len())?;
    output.flush()
}

fn lock<T: ?Sized>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}
