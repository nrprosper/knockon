use std::path::Path;
use std::process::Command;
use std::time::Duration;
use std::{fs, io};

use knockon_protocol::{NewParameter, Plan, Query, Response};

use crate::connection::{Connection, RunningDaemon};
use crate::edits::refuse_edits;
use crate::report::Report;
use crate::symbols;

const SYMBOLS: usize = 4;
const FUNCTIONS: usize = 6;

/// Plans many refactorings. Then one is written and undone, so the project ends as it was.
pub fn measure(project: &Path, report: &mut Report) -> io::Result<()> {
    refuse_edits(project)?;
    let groups = symbols::pick(project, SYMBOLS)?;
    let mut running = RunningDaemon::start(project, report)?;
    let connection = &mut running.connection;

    let mut widest = None;
    for (name, symbols) in &groups {
        let mut asked = Asked::default();
        for symbol in symbols {
            let new = format!("{}Renamed", symbol.name);
            let query = symbol.ask(|file, line, column| Query::Rename {
                file,
                line,
                column,
                name: new.clone(),
            });
            let plan = asked.ask(connection, query.clone())?;
            if let Some(files) = plan.map(|plan| plan.files)
                && widest.as_ref().is_none_or(|(most, _)| files > *most)
            {
                widest = Some((files, query));
            }
        }
        asked.report(&format!("Rename, {name}"), report);
    }

    let mut moves = Asked::default();
    for symbol in groups.iter().flat_map(|(_, symbols)| symbols) {
        let file = symbol.file.file_name().unwrap_or_default();
        let to = symbol.file.with_file_name("moved").join(file);
        let from = symbol.file.clone();
        moves.ask(connection, Query::Move { from, to })?;
    }
    moves.report("Move", report);

    let mut signatures = Asked::default();
    for query in signatures_of(project)? {
        signatures.ask(connection, query)?;
    }
    if !signatures.plans.is_empty() {
        signatures.report("New parameter", report);
    }

    if let Some((files, query)) = widest {
        let written = write(connection, query)?;
        let undone = write(connection, Query::Undo)?;
        report.time("Write", &[written, undone], None);
        report.fact("Files written", files);
        refuse_edits(project)?;
    }
    running.stop(report)
}

fn write(connection: &mut Connection, query: Query) -> io::Result<Duration> {
    let answer = connection.ask(query)?;
    let Some(Response::Plan(plan)) = answer.responses.first() else {
        return Err(io::Error::other(format!("no plan: {:?}", answer.responses)));
    };
    let answer = connection.ask(Query::Apply { plan: plan.id })?;
    match answer.responses.last() {
        Some(Response::Applied(_)) => Ok(answer.complete),
        other => Err(io::Error::other(format!("not written: {other:?}"))),
    }
}

#[derive(Default)]
struct Asked {
    plans: Vec<Duration>,
    checks: Vec<Duration>,
    files: u32,
    notes: usize,
    problems: usize,
    refused: usize,
}

impl Asked {
    fn ask(&mut self, connection: &mut Connection, query: Query) -> io::Result<Option<Plan>> {
        let answer = match connection.ask(query.clone()) {
            Ok(answer) => answer,
            Err(error) => {
                self.refused += 1;
                eprintln!("{query:?}: {error}");
                return Ok(None);
            }
        };
        let mut plan = None;
        for response in answer.responses {
            match response {
                Response::Plan(found) => {
                    self.files += found.files;
                    self.notes += found.notes.len();
                    for note in &found.notes {
                        eprintln!("{}: {note:?}", found.title);
                    }
                    plan = Some(found);
                }
                Response::Impact(page) => {
                    self.problems += page.problems.len();
                    for found in &page.problems {
                        eprintln!("{query:?}: {:?}", found.problem);
                    }
                }
                other => eprintln!("{query:?}: {other:?}"),
            }
        }
        if plan.is_some() {
            self.plans.push(answer.first);
            self.checks.push(answer.complete);
        }
        Ok(plan)
    }

    fn report(&self, name: &str, report: &mut Report) {
        if self.plans.is_empty() {
            return report.fail(format!("{name}: no plan at all"));
        }
        report.time(&format!("{name}, preview"), &self.plans, None);
        report.time(&format!("{name}, checked"), &self.checks, None);
        let found = format!(
            "{} files, {} notes, {} new errors, {} refused",
            self.files, self.notes, self.problems, self.refused
        );
        report.fact(name, found);
    }
}

/// Adds a parameter in front of some exported functions.
fn signatures_of(project: &Path) -> io::Result<Vec<Query>> {
    let output = Command::new("git")
        .arg("-C")
        .arg(project)
        .args([
            "grep",
            "-n",
            "--column",
            "-E",
            r"^export function [a-zA-Z]+\([a-z]+: [a-z]+\)",
        ])
        .args(["--", "*.ts"])
        .output()?;
    let found = String::from_utf8_lossy(&output.stdout).into_owned();
    let found: Vec<_> = found.lines().collect();
    let step = found.len().div_ceil(FUNCTIONS).max(1);
    let queries = found.into_iter().step_by(step).filter_map(|line| {
        let mut parts = line.splitn(4, ':');
        let file = project.join(parts.next()?);
        let number = parts.next()?.parse().ok()?;
        let text = parts.nth(1)?;
        fs::metadata(&file).ok()?;
        let own = text.split_once('(')?.1.split_once(')')?.0;
        Some(Query::ChangeSignature {
            file,
            line: number,
            column: 17,
            parameters: vec![
                NewParameter {
                    from: None,
                    text: "added: number".to_owned(),
                    argument: Some("0".to_owned()),
                },
                NewParameter {
                    from: Some(0),
                    text: own.to_owned(),
                    argument: None,
                },
            ],
        })
    });
    Ok(queries.collect())
}
