use std::ffi::OsStr;
use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Stdio};
use std::sync::mpsc::{self, Receiver};
use std::thread;
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use crate::sample::{Sample, labels, text, texts};
use crate::shared::{self, WAIT};

const VERSION: &str = "2026-07-28";

/// A coding agent that talks to `knockon mcp`.
struct Agent {
    child: Child,
    input: Option<ChildStdin>,
    messages: Receiver<Value>,
    last_id: u64,
}

fn meta() -> Value {
    json!({
        "io.modelcontextprotocol/protocolVersion": VERSION,
        "io.modelcontextprotocol/clientCapabilities": {},
        "io.modelcontextprotocol/clientInfo": { "name": "test", "version": "1" },
    })
}

impl Agent {
    fn start(sample: &Sample) -> Self {
        Self::start_in(sample, &[sample.root.as_os_str()])
    }

    fn start_in(sample: &Sample, arguments: &[&OsStr]) -> Self {
        let mut child = shared::knockon(&sample.folder)
            .arg("mcp")
            .args(arguments)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let output = BufReader::new(child.stdout.take().unwrap());
        let (sender, messages) = mpsc::channel();
        thread::spawn(move || {
            for line in output.lines() {
                let message = serde_json::from_str(&line.unwrap()).unwrap();
                if sender.send(message).is_err() {
                    break;
                }
            }
        });
        Self {
            input: child.stdin.take(),
            child,
            messages,
            last_id: 0,
        }
    }

    fn write(&mut self, line: &str) {
        writeln!(self.input.as_mut().unwrap(), "{line}").unwrap();
    }

    fn send(&mut self, method: &str, parameters: &Value) -> u64 {
        self.last_id += 1;
        let id = self.last_id;
        let message = json!({
            "jsonrpc": "2.0", "id": id, "method": method, "params": parameters,
        });
        self.write(&message.to_string());
        id
    }

    fn next(&self) -> Value {
        self.messages.recv_timeout(WAIT).unwrap()
    }

    fn request(&mut self, method: &str, parameters: Value) -> Value {
        let id = self.send(method, &parameters);
        let answer = self.next();
        assert_eq!(answer["id"], id, "{answer}");
        assert_eq!(answer["jsonrpc"], "2.0");
        answer
    }

    /// The text of a tool and whether it failed.
    fn call(&mut self, tool: &str, arguments: Value) -> (String, bool) {
        let parameters = json!({ "_meta": meta(), "name": tool, "arguments": arguments });
        let answer = self.request("tools/call", parameters);
        let result = &answer["result"];
        assert_eq!(result["resultType"], "complete", "{answer}");
        let is_error = result["isError"].as_bool().unwrap();
        (text(&result["content"][0], "text").to_owned(), is_error)
    }

    fn ask(&mut self, tool: &str, arguments: Value) -> String {
        let (text, is_error) = self.call(tool, arguments);
        assert!(!is_error, "{text}");
        text
    }

    /// Closes the input, which is how an agent says goodbye.
    fn leave(&mut self) {
        drop(self.input.take());
        let deadline = Instant::now() + Duration::from_secs(2);
        while self.child.try_wait().unwrap().is_none() {
            assert!(Instant::now() < deadline, "the server stays");
            thread::sleep(Duration::from_millis(5));
        }
    }
}

impl Drop for Agent {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

#[test]
fn speaks_the_newest_protocol() {
    let sample = Sample::new("mcp-new");
    let mut agent = Agent::start(&sample);
    let found = agent.request("server/discover", json!({ "_meta": meta() }));
    let found = &found["result"];
    assert_eq!(found["supportedVersions"], json!([VERSION]));
    assert_eq!(found["resultType"], "complete");
    assert_eq!(
        found["_meta"]["io.modelcontextprotocol/serverInfo"]["name"],
        "knockon"
    );

    let list = agent.request("tools/list", json!({ "_meta": meta() }));
    let list = &list["result"];
    assert!(list["ttlMs"].is_u64() && list["cacheScope"].is_string());
    for tool in list["tools"].as_array().unwrap() {
        assert_eq!(tool["annotations"]["readOnlyHint"], true);
        assert_eq!(tool["inputSchema"]["type"], "object");
        for required in texts(&tool["inputSchema"]["required"]) {
            assert!(tool["inputSchema"]["properties"][required].is_object());
        }
    }

    let mut code = |method: &str, parameters: Value| {
        agent.request(method, parameters)["error"]["code"].as_i64()
    };
    assert_eq!(code("tools/list", json!({})), Some(-32602));
    assert_eq!(code("nothing", json!({ "_meta": meta() })), Some(-32601));
    assert_eq!(
        code("tools/call", json!({ "_meta": meta(), "name": "no" })),
        Some(-32602)
    );
    let mut other = meta();
    other["io.modelcontextprotocol/protocolVersion"] = json!("1900-01-01");
    let refused = agent.request("tools/list", json!({ "_meta": other }));
    assert_eq!(refused["error"]["code"], -32022);
    assert_eq!(refused["error"]["data"]["supported"], json!([VERSION]));
    agent.write("not json");
    assert_eq!(agent.next()["error"]["code"], -32700);
    agent.leave();
}

#[test]
fn speaks_the_protocol_with_a_handshake() {
    let sample = Sample::new("mcp-old");
    let mut agent = Agent::start(&sample);
    for (asked, given) in [("2025-06-18", "2025-06-18"), ("2024-01-01", "2025-11-25")] {
        let hello = json!({ "protocolVersion": asked, "capabilities": {} });
        let hello = agent.request("initialize", hello);
        assert_eq!(hello["result"]["protocolVersion"], given);
        assert_eq!(hello["result"]["serverInfo"]["name"], "knockon");
    }
    agent.write(r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#);
    assert_eq!(agent.request("ping", json!({}))["result"], json!({}));
    let list = agent.request("tools/list", json!({}));
    assert_eq!(list["result"]["tools"].as_array().unwrap().len(), 10);
    let call = json!({ "name": "find_symbol", "arguments": { "name": "CardGateway" } });
    let answer = agent.request("tools/call", call);
    let found = text(&answer["result"]["content"][0], "text");
    assert_eq!(
        found,
        "class CardGateway  src/modules/orders/services/cardGateway.ts:6\n"
    );
    agent.leave();
}

#[test]
fn an_agent_hears_what_its_last_edit_breaks() {
    let sample = Sample::new("mcp-edit");
    let mut agent = Agent::start(&sample);
    let label = &labels("changes")[0];
    let (file, old, new) = (
        text(label, "file"),
        text(label, "replace"),
        text(label, "with"),
    );
    let place = format!("{file}:22  TS2532");
    // Without a pause between the edit and the question.
    for _ in 0..10 {
        sample.replace(file, old, new);
        let broken = agent.ask("check_files", json!({ "files": [file] }));
        assert!(broken.contains(&place), "{broken}");
        sample.replace(file, new, old);
        let calm = agent.ask("check_files", json!({ "files": [file] }));
        assert!(calm.starts_with("No errors"), "{calm}");
    }
    sample.replace(file, old, new);
    let broken = agent.ask("check_impact", json!({}));
    for expected in texts(&label["breaks"]) {
        let (place, code) = expected.split_once(' ').unwrap();
        let expected = format!("{place}  {code}");
        assert!(broken.contains(&expected), "{expected} in {broken}");
    }
}

#[test]
fn agents_in_copies_share_the_engine_and_see_only_their_own_edits() {
    let sample = Sample::new("mcp-copies");
    let label = &labels("changes")[0];
    let (file, old, new) = (
        text(label, "file"),
        text(label, "replace"),
        text(label, "with"),
    );
    let folders = ["one", "two"].map(|name| sample.folder.join(name));
    let mut agents = folders.each_ref().map(|folder| {
        sample.git(&[
            "worktree",
            "add",
            "--quiet",
            "--detach",
            folder.to_str().unwrap(),
        ]);
        symlink(
            sample.root.join("node_modules"),
            folder.join("node_modules"),
        )
        .unwrap();
        let copy_of = OsStr::new("--copy-of");
        let arguments = [folder.as_os_str(), copy_of, sample.root.as_os_str()];
        Agent::start_in(&sample, &arguments)
    });
    let edit = |folder: &Path, file: &str, old: &str, new: &str| {
        let text = fs::read_to_string(folder.join(file)).unwrap();
        assert!(text.contains(old));
        fs::write(folder.join(file), text.replacen(old, new, 1)).unwrap();
    };
    edit(&folders[0], file, old, new);
    let broken = agents[0].ask("check_impact", json!({}));
    for expected in texts(&label["breaks"]) {
        let (place, code) = expected.split_once(' ').unwrap();
        let expected = format!("{place}  {code}");
        assert!(broken.contains(&expected), "{expected} in {broken}");
    }
    let calm = agents[1].ask("check_impact", json!({}));
    assert!(calm.contains("no code has changed"), "{calm}");
    sample.assert_untouched();
    let has_own = |folder: &PathBuf| sample.has_daemon(folder);
    assert_eq!(folders.each_ref().map(has_own), [false, false]);

    // Other compiler options can't be shared.
    edit(
        &folders[1],
        "tsconfig.json",
        "\"src\", \"test\"",
        "\"test\", \"src\"",
    );
    let calm = agents[1].ask("check_files", json!({ "files": ["src/main.ts"] }));
    assert!(calm.starts_with("No errors"), "{calm}");
    assert_eq!(folders.each_ref().map(has_own), [false, true]);
    shared::stop_daemon_of(&sample.folder, &folders[1]);
}

#[test]
fn a_folder_of_another_repository_is_no_copy() {
    let (sample, other) = (Sample::new("mcp-mine"), Sample::new("mcp-other"));
    let arguments = [
        other.root.as_os_str(),
        OsStr::new("--copy-of"),
        sample.root.as_os_str(),
    ];
    let mut agent = Agent::start_in(&sample, &arguments);
    let (said, is_error) = agent.call("check_impact", json!({}));
    assert!(
        is_error && said.contains("is no copy of this project"),
        "{said}"
    );
}

#[test]
fn no_tool_writes_a_file() {
    let sample = Sample::new("mcp-read");
    let mut agent = Agent::start(&sample);
    let findings = [
        (
            "find_symbol",
            json!({ "name": "findOne" }),
            "UsersController.findOne",
        ),
        (
            "describe_symbol",
            json!({ "symbol": "OrdersService.place" }),
            "amount: number): Receipt",
        ),
        (
            "find_usages",
            json!({ "symbol": "findOne", "file": "src/modules/users/services/users.ts" }),
            "5 usages",
        ),
        (
            "outline_file",
            json!({ "file": "src/common/money.ts" }),
            "function formatMoney",
        ),
        (
            "check_files",
            json!({ "files": ["src/main.ts"] }),
            "No errors in 1 file",
        ),
        ("check_impact", json!({}), "no code has changed"),
        (
            "read_nest_app",
            json!({ "part": "routes" }),
            "GET /users/:id",
        ),
        (
            "preview_rename",
            json!({ "symbol": "UsersService.findOne", "new_name": "getOne" }),
            "Only the user can write this, after seeing it: \
             knockon rename UsersService.findOne getOne",
        ),
        (
            "preview_move",
            json!({ "from": "src/common/money.ts", "to": "src/common/cash.ts" }),
            "+export { formatMoney } from './cash';",
        ),
        (
            "preview_parameters",
            json!({ "symbol": "OrdersService.place" }),
            "0: userId: number",
        ),
        (
            "preview_parameters",
            json!({ "symbol": "OrdersService.place", "parameters": [
                { "from": 1, "text": "amount: number" }, { "from": 0, "text": "userId: number" },
            ] }),
            "+    return this.orders.place(body.amount, body.userId);",
        ),
    ];
    let list = agent.request("tools/list", json!({ "_meta": meta() }));
    for tool in list["result"]["tools"].as_array().unwrap() {
        let is_tried = findings.iter().any(|(name, ..)| tool["name"] == *name);
        assert!(is_tried, "{} isn't tried", tool["name"]);
    }
    for (tool, arguments, expected) in findings {
        let found = agent.ask(tool, arguments);
        assert!(found.contains(expected), "{tool}: {found}");
        sample.assert_untouched();
    }
    for (tool, arguments, expected) in [
        (
            "find_usages",
            json!({ "symbol": "findOne" }),
            "can mean 4 symbols",
        ),
        ("find_usages", json!({}), "missing field `symbol`"),
        (
            "find_usages",
            json!({ "symbol": "a", "lines": 1 }),
            "unknown field `lines`",
        ),
        (
            "outline_file",
            json!({ "file": "../../../etc/passwd" }),
            "outside the project",
        ),
        (
            "outline_file",
            json!({ "file": "/etc/passwd" }),
            "outside the project",
        ),
        (
            "preview_move",
            json!({ "from": "src/main.ts", "to": "../main.ts" }),
            "outside",
        ),
    ] {
        let (said, is_error) = agent.call(tool, arguments);
        assert!(is_error && said.contains(expected), "{tool}: {said}");
    }
}

#[test]
fn a_cancelled_call_stays_silent() {
    let sample = Sample::new("mcp-cancel");
    let mut agent = Agent::start(&sample);
    let mut meta = meta();
    meta["progressToken"] = json!("reading");
    // The project isn't read yet, so this takes a while.
    let call = json!({ "_meta": meta, "name": "check_impact", "arguments": {} });
    let cancelled = agent.send("tools/call", &call);
    let progress = agent.next();
    assert_eq!(progress["method"], "notifications/progress");
    assert_eq!(progress["params"]["progressToken"], "reading");
    let cancel = json!({
        "jsonrpc": "2.0",
        "method": "notifications/cancelled",
        "params": { "requestId": cancelled },
    });
    agent.write(&cancel.to_string());
    let call = json!({ "_meta": self::meta(), "name": "check_impact", "arguments": {} });
    let wanted = agent.send("tools/call", &call);
    loop {
        let message = agent.next();
        assert_ne!(message["id"], cancelled, "{message}");
        if message["id"] == wanted {
            break;
        }
    }
}

#[test]
fn an_agent_can_leave_before_the_answer() {
    let sample = Sample::new("mcp-leave");
    let mut agent = Agent::start(&sample);
    let mut meta = meta();
    meta["progressToken"] = json!(1);
    let call = json!({ "_meta": meta, "name": "check_impact", "arguments": {} });
    agent.send("tools/call", &call);
    assert_eq!(agent.next()["method"], "notifications/progress");
    agent.leave();
    let rest: Vec<_> = agent.messages.iter().collect();
    assert!(
        rest.iter().all(|message| message["result"].is_null()),
        "{rest:?}"
    );
}
