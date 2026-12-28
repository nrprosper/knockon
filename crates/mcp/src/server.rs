use std::collections::HashMap;
use std::io::{self, BufRead, Write};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::thread;

use knockon_ask::{AskError, Connection, Project, Stopper, ask};
use serde_json::{Value, json};

use crate::messages::{
    Era, INVALID_PARAMETERS, INVALID_REQUEST, PARSE_ERROR, Refusal, UNKNOWN_METHOD, discovery, era,
    handshake, progress, refusal, result, tool_list, tool_result,
};
use crate::tools;

/// Answers one JSON message per line until the input ends.
///
/// Each call has a connection of its own, so an agent that waits keeps no daemon alive.
pub fn serve<O: Write + Send>(
    project: &Project,
    input: impl BufRead,
    output: O,
    connect: impl Fn(Daemon) -> Connection + Sync,
) -> io::Result<()> {
    let server = Server {
        project,
        connect,
        output: Mutex::new(output),
        running: Mutex::default(),
    };
    let mut had_handshake = false;
    thread::scope(|scope| {
        for line in input.split(b'\n') {
            let line = match line {
                Ok(line) => line,
                Err(error) => {
                    server.stop_all();
                    return Err(error);
                }
            };
            if line.trim_ascii().is_empty() {
                continue;
            }
            let Ok(message) = serde_json::from_slice::<Value>(&line) else {
                let reason = Refusal::new(PARSE_ERROR, "this line is not JSON");
                server.send(&refusal(None, reason));
                continue;
            };
            server.receive(message, &mut had_handshake, scope);
        }
        server.stop_all();
        Ok(())
    })
}

/// Which daemon to ask.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Daemon {
    Usual,
    /// Agents in a copy usually share the project's daemon. This one belongs to the copy.
    ForThisFolder,
}

struct Server<'a, O, C> {
    project: &'a Project,
    connect: C,
    output: Mutex<O>,
    /// The calls that wait for an answer, by their id as JSON.
    running: Mutex<HashMap<String, Stopper>>,
}

struct Call {
    id: Value,
    era: Era,
    name: String,
    arguments: Value,
    progress_token: Option<Value>,
}

impl<O: Write + Send, C: Fn(Daemon) -> Connection + Sync> Server<'_, O, C> {
    fn receive<'s>(
        &'s self,
        message: Value,
        had_handshake: &mut bool,
        scope: &'s thread::Scope<'s, '_>,
    ) {
        let method = message["method"].as_str().unwrap_or_default().to_owned();
        let parameters = &message["params"];
        let id = &message["id"];
        if id.is_null() {
            if method == "notifications/cancelled" {
                self.stop(&parameters["requestId"]);
            }
            return;
        }
        if method.is_empty() {
            let reason = Refusal::new(INVALID_REQUEST, "a request needs a method");
            return self.send(&refusal(Some(id), reason));
        }
        if method == "initialize" {
            *had_handshake = true;
            return self.send(&result(id, handshake(parameters), Era::WithHandshake));
        }
        let era = match era(parameters, *had_handshake) {
            Ok(era) => era,
            Err(reason) => return self.send(&refusal(Some(id), reason)),
        };
        match (method.as_str(), era) {
            ("server/discover", Era::Modern) => self.send(&result(id, discovery(), era)),
            ("ping", Era::WithHandshake) => self.send(&result(id, json!({}), era)),
            ("tools/list", _) => {
                self.send(&result(id, tool_list(tools::list(), era), era));
            }
            ("tools/call", _) => {
                let name = parameters["name"].as_str().unwrap_or_default().to_owned();
                if !tools::is_known(&name) {
                    let reason = Refusal::new(INVALID_PARAMETERS, format!("no tool {name}"));
                    return self.send(&refusal(Some(id), reason));
                }
                let token = &parameters["_meta"]["progressToken"];
                let call = Call {
                    id: id.clone(),
                    era,
                    name,
                    arguments: parameters["arguments"].clone(),
                    progress_token: (!token.is_null()).then(|| token.clone()),
                };
                let connection = (self.connect)(Daemon::Usual);
                self.lock()
                    .insert(call.id.to_string(), connection.stopper());
                scope.spawn(move || self.answer(&call, connection));
            }
            _ => {
                let reason = Refusal::new(UNKNOWN_METHOD, format!("no method {method}"));
                self.send(&refusal(Some(id), reason));
            }
        }
    }

    fn answer(&self, call: &Call, mut connection: Connection) {
        let mut answer = self.ask(call, &mut connection);
        if matches!(answer, Err(AskError::NeedsOwnEngine(_))) {
            connection = (self.connect)(Daemon::ForThisFolder);
            // Nothing stands here when the call was cancelled meanwhile.
            match self.lock().get_mut(&call.id.to_string()) {
                Some(stopper) => *stopper = connection.stopper(),
                None => return,
            }
            answer = self.ask(call, &mut connection);
        }
        // A cancelled call must stay silent.
        if self.lock().remove(&call.id.to_string()).is_none() {
            return;
        }
        let answer = match answer {
            Ok(text) => tool_result(&text, false),
            Err(error) => tool_result(&error.to_string(), true),
        };
        self.send(&result(&call.id, answer, call.era));
    }

    fn ask(&self, call: &Call, connection: &mut Connection) -> Result<String, AskError> {
        let question = tools::question(&call.name, call.arguments.clone())?;
        let mut last = None;
        connection.wait_until_ready(&mut |done, total| {
            // The numbers have to grow.
            if let Some(token) = &call.progress_token
                && last.is_none_or(|last| done > last)
            {
                last = Some(done);
                self.send(&progress(token, done, total));
            }
        })?;
        let hint = tools::how_to_write(&question);
        let answer = ask(question, self.project, connection)?;
        Ok(tools::shown(&answer, self.project, hint))
    }

    fn stop(&self, id: &Value) {
        if let Some(stopper) = self.lock().remove(&id.to_string()) {
            stopper.stop();
        }
    }

    fn stop_all(&self) {
        for (_, stopper) in self.lock().drain() {
            stopper.stop();
        }
    }

    fn send(&self, message: &Value) {
        let mut output = self.output.lock().unwrap_or_else(PoisonError::into_inner);
        // When nobody reads any more, the input ends too.
        let _ = writeln!(output, "{message}").and_then(|()| output.flush());
    }

    fn lock(&self) -> MutexGuard<'_, HashMap<String, Stopper>> {
        self.running.lock().unwrap_or_else(PoisonError::into_inner)
    }
}
