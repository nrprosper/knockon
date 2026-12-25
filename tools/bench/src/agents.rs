use std::io::{self, BufRead, BufReader, Write};
use std::path::Path;
use std::process::{ChildStdin, ChildStdout, Stdio};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use crate::connection::RunningDaemon;
use crate::memory;
use crate::report::Report;
use crate::symbols;

const USAGES_MS: f64 = 200.0;
const SYMBOLS: usize = 8;
const ROUNDS: usize = 10;

/// Asks as scripts and coding agents do, each time for the latest state of the files.
pub fn measure(project: &Path, report: &mut Report) -> io::Result<()> {
    let groups = symbols::pick(project, SYMBOLS)?;
    let running = RunningDaemon::start(project, report)?;
    let mut server = running
        .command()?
        .arg("mcp")
        .arg(project)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()?;
    let (Some(input), Some(output)) = (server.stdin.take(), server.stdout.take()) else {
        return Err(io::Error::other("the server has no input or output"));
    };
    let mut agent = Agent {
        input,
        output: BufReader::new(output),
        last_id: 0,
    };

    let mut found = 0;
    for (name, symbols) in &groups {
        let (mut commands, mut calls) = (Vec::new(), Vec::new());
        for symbol in symbols {
            let file = symbol.file.strip_prefix(project).unwrap_or(&symbol.file);
            let place = format!("{}:{}:{}", file.display(), symbol.line, symbol.name);
            // The first question about a symbol is the engine's own work.
            agent.call("find_usages", &json!({ "symbol": place }))?;
            for _ in 0..ROUNDS {
                let (text, time) = agent.call("find_usages", &json!({ "symbol": place }))?;
                found += text.lines().count();
                calls.push(time);
                let asked = Instant::now();
                let command = running
                    .command()?
                    .args(["usages", &place])
                    .current_dir(project)
                    .output()?;
                commands.push(asked.elapsed());
                if !command.status.success() {
                    let reason = String::from_utf8_lossy(&command.stderr);
                    report.fail(format!("usages {place}: {reason}"));
                }
            }
        }
        let limit = Some(USAGES_MS);
        report.time(&format!("Command, usages, {name}"), &commands, limit);
        report.time(&format!("Agent, usages, {name}"), &calls, limit);
    }
    let mut outlines = Vec::new();
    for symbol in groups.iter().flat_map(|(_, symbols)| symbols) {
        let file = symbol.file.strip_prefix(project).unwrap_or(&symbol.file);
        outlines.push(agent.call("outline_file", &json!({ "file": file }))?.1);
    }
    report.time("Agent, outline of a file", &outlines, None);
    report.fact("Lines answered to the agent", found);
    let memory = memory::of_tree(server.id())?;
    report.fact(
        "Memory of the agent's server",
        format!("{} MB", memory.peak_mb),
    );

    drop(agent);
    let left = Instant::now();
    server.wait()?;
    report.time("Agent, stop", &[left.elapsed()], None);
    running.stop(report)
}

struct Agent {
    input: ChildStdin,
    output: BufReader<ChildStdout>,
    last_id: u64,
}

impl Agent {
    fn call(&mut self, tool: &str, arguments: &Value) -> io::Result<(String, Duration)> {
        self.last_id += 1;
        let message = json!({
            "jsonrpc": "2.0",
            "id": self.last_id,
            "method": "tools/call",
            "params": {
                "name": tool,
                "arguments": arguments,
                "_meta": {
                    "io.modelcontextprotocol/protocolVersion": "2026-07-28",
                    "io.modelcontextprotocol/clientCapabilities": {},
                },
            },
        });
        let asked = Instant::now();
        writeln!(self.input, "{message}")?;
        let mut line = String::new();
        self.output.read_line(&mut line)?;
        let time = asked.elapsed();
        let answer: Value = serde_json::from_str(&line)?;
        let result = &answer["result"];
        match result["content"][0]["text"].as_str() {
            Some(text) if result["isError"] == false => Ok((text.to_owned(), time)),
            _ => Err(io::Error::other(format!("{tool} failed: {answer}"))),
        }
    }
}
