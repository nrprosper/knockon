use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;
use std::{fs, io};

use knockon_protocol::{ImpactPage, ImpactScope, Query, Response};

use crate::connection::{Answer, Connection, RunningDaemon};
use crate::report::Report;
use crate::symbols::{self, Symbol};

/// People still search while the edits are followed.
const LOOKUP_MS: f64 = 200.0;
const CANDIDATES: usize = 60;
const PER_GROUP: usize = 3;
const LOOKUPS: usize = 40;
const UNCOMMITTED: Query = Query::Impact {
    scope: ImpactScope::Uncommitted,
};

/// Edits one symbol at a time, asks what that breaks, and puts the file back.
pub fn measure(project: &Path, report: &mut Report) -> io::Result<()> {
    refuse_edits(project)?;
    let groups = symbols::pick(project, CANDIDATES)?;
    let mut running = RunningDaemon::start(project, report)?;
    let connection = &mut running.connection;

    let all = groups.iter().flat_map(|(_, symbols)| symbols);
    let bodies = all.filter_map(|symbol| Some((symbol, inside_body(symbol)?)));
    let bodies: Vec<_> = bodies.take(PER_GROUP).collect();
    if let Some((symbol, text)) = bodies.first() {
        let answer = ask_about(symbol, text, connection)?;
        report.time("First impact after indexing", &[answer.complete], None);
    }
    measure_group("only its body", &bodies, connection, report)?;
    let mut widest = None;
    for (name, symbols) in &groups {
        let edits = symbols.iter().rev();
        let edits = edits.filter_map(|symbol| Some((symbol, new_shape(symbol)?)));
        let edits: Vec<_> = edits.take(PER_GROUP).collect();
        measure_group(&format!("shape, {name}"), &edits, connection, report)?;
        widest = edits.into_iter().next().or(widest);
    }
    if let Some((symbol, text)) = widest {
        look_up_meanwhile(symbol, &text, &groups[0].1, connection, report)?;
    }
    running.stop(report)
}

fn measure_group(
    name: &str,
    edits: &[(&Symbol, String)],
    connection: &mut Connection,
    report: &mut Report,
) -> io::Result<()> {
    if edits.is_empty() {
        return Ok(());
    }
    let (mut first, mut complete, mut found) = (Vec::new(), Vec::new(), Vec::new());
    for (symbol, text) in edits {
        let answer = ask_about(symbol, text, connection)?;
        found.push(format!("{} {}", symbol.name, describe(&answer)));
        first.push(answer.first);
        complete.push(answer.complete);
    }
    report.time(&format!("Changed symbols, {name}"), &first, None);
    report.time(&format!("Impact, {name}"), &complete, None);
    report.fact(&format!("Found, {name}"), found.join("; "));
    Ok(())
}

fn ask_about(symbol: &Symbol, text: &str, connection: &mut Connection) -> io::Result<Answer> {
    let edited = Edited::new(&symbol.file, text)?;
    connection.wait_for_change()?;
    let answer = connection.ask(UNCOMMITTED)?;
    drop(edited);
    connection.wait_for_change()?;
    Ok(answer)
}

fn describe(answer: &Answer) -> String {
    let mut total = ImpactPage::default();
    for response in &answer.responses {
        if let Response::Impact(page) = response {
            total.usages.extend(page.usages.iter().cloned());
            total.problems.extend(page.problems.iter().cloned());
            total.is_partial |= page.is_partial;
        }
    }
    let more = if total.is_partial { ", partial" } else { "" };
    let (usages, errors) = (total.usages.len(), total.problems.len());
    format!("{usages} usages and {errors} errors{more}")
}

/// Asks for usages while a wide change is being followed.
fn look_up_meanwhile(
    symbol: &Symbol,
    text: &str,
    others: &[Symbol],
    connection: &mut Connection,
    report: &mut Report,
) -> io::Result<()> {
    let edited = Edited::new(&symbol.file, text)?;
    connection.wait_for_change()?;
    let running = connection.start(UNCOMMITTED);
    let mut times = Vec::new();
    for other in others.iter().cycle().take(LOOKUPS) {
        let query = other.ask(|file, line, column| Query::Usages { file, line, column });
        times.push(connection.ask(query)?.complete);
        std::thread::sleep(Duration::from_millis(50));
    }
    connection.cancel(running);
    drop(edited);
    report.time("Usages while impact runs", &times, Some(LOOKUP_MS));
    Ok(())
}

/// A file with other text, until this is dropped.
struct Edited {
    file: PathBuf,
    before: Vec<u8>,
}

impl Edited {
    fn new(file: &Path, text: &str) -> io::Result<Self> {
        let before = fs::read(file)?;
        let edited = Self {
            file: file.to_owned(),
            before,
        };
        fs::write(file, text)?;
        Ok(edited)
    }
}

impl Drop for Edited {
    fn drop(&mut self) {
        if let Err(error) = fs::write(&self.file, &self.before) {
            eprintln!("can't put {} back: {error}", self.file.display());
        }
    }
}

// Someone's work must never be mixed with test edits.
fn refuse_edits(project: &Path) -> io::Result<()> {
    let status = Command::new("git")
        .arg("-C")
        .arg(project)
        .args(["status", "--porcelain"])
        .output()?;
    if status.status.success() && status.stdout.is_empty() {
        return Ok(());
    }
    let reason = "this measurement edits files, so the project must have no changes of its own";
    Err(io::Error::other(reason))
}

/// Gives a function one more parameter, or a type one more member.
fn new_shape(symbol: &Symbol) -> Option<String> {
    edit_declaration(symbol, |line| {
        let start = format!("function {}(", symbol.name);
        if line.contains(&start) {
            return Some(line.replacen(&start, &format!("{start}added: symbol, "), 1));
        }
        let is_type = line.contains("interface ") && line.ends_with('{');
        is_type.then(|| format!("{line} added: symbol;"))
    })
}

fn inside_body(symbol: &Symbol) -> Option<String> {
    edit_declaration(symbol, |line| {
        let is_function = line.contains("function ") && line.ends_with('{');
        is_function.then(|| format!("{line} String(1);"))
    })
}

fn edit_declaration(symbol: &Symbol, edit: impl Fn(&str) -> Option<String>) -> Option<String> {
    let text = fs::read_to_string(&symbol.file).ok()?;
    let line = text.lines().nth(symbol.line as usize - 1)?;
    let edited = edit(line)?;
    let start: usize = text
        .split_inclusive('\n')
        .take(symbol.line as usize - 1)
        .map(str::len)
        .sum();
    let rest = &text[start + line.len()..];
    Some(format!("{}{edited}{rest}", &text[..start]))
}
