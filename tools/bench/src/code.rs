use std::collections::BTreeSet;
use std::io;
use std::path::Path;
use std::time::Duration;

use knockon_protocol::{Query, Response};

use crate::connection::{Connection, RunningDaemon};
use crate::git::open;
use crate::interface::{REDRAW_MS, Runtime};
use crate::report::Report;
use crate::symbols;

/// The limit for usages, which people notice in the same way.
const LOOKUP_MS: f64 = 200.0;
const SYMBOLS: usize = 40;
const TYPED: [&str; 6] = ["service", "user", "ctrl", "createorder", "index", "xq"];
const ROUNDS: usize = 5;

pub fn measure(project: &Path, report: &mut Report) -> io::Result<()> {
    let groups = symbols::pick(project, SYMBOLS)?;
    let symbols: Vec<_> = groups.iter().flat_map(|(_, symbols)| symbols).collect();
    let mut running = RunningDaemon::start(project, report)?;
    let connection = &mut running.connection;

    let search = |text: &str| Query::Symbols {
        text: text.to_owned(),
    };
    let first = connection.ask(search(&symbols[0].name))?.complete;
    report.time("First symbol search after indexing", &[first], None);
    let mut searches = Vec::new();
    for symbol in &symbols {
        let start = symbol.name.chars().take(4).collect::<String>();
        searches.push(connection.ask(search(&start))?.complete);
        let answer = connection.ask(search(&symbol.name))?;
        searches.push(answer.complete);
        let is_first = matches!(&answer.responses[..], [Response::Symbols { symbols, .. }]
            if symbols.first().is_some_and(|found| found.name == symbol.name));
        if !is_first {
            report.fail(format!(
                "{} is not the first result for its own name",
                symbol.name
            ));
        }
    }
    report.time("Symbol search", &searches, Some(LOOKUP_MS));

    let mut times = [const { Vec::new() }; 3];
    for symbol in &symbols {
        let queries = [
            symbol.ask(|file, line, column| Query::Definition { file, line, column }),
            symbol.ask(|file, line, column| Query::Describe { file, line, column }),
            symbol.ask(|file, _, _| Query::Outline { file }),
        ];
        for (times, query) in times.iter_mut().zip(queries) {
            times.push(connection.ask(query)?.complete);
        }
    }
    for (name, times) in ["Definition", "Type of a name", "Outline"]
        .iter()
        .zip(&times)
    {
        report.time(name, times, Some(LOOKUP_MS));
    }

    let files: BTreeSet<_> = symbols.iter().map(|symbol| symbol.file.clone()).collect();
    for name in ["Type errors, one file", "Type errors, one file again"] {
        let check = |file: &std::path::PathBuf| {
            let files = vec![file.clone()];
            Ok(connection.ask(Query::Problems { files })?.complete)
        };
        let times: io::Result<Vec<_>> = files.iter().map(check).collect();
        report.time(name, &times?, None);
    }
    running.stop(report)?;
    find_files(project, report)
}

// Each key press draws what was typed, and then the files that fit.
fn find_files(project: &Path, report: &mut Report) -> io::Result<()> {
    let runtime = Runtime::new()?;
    let mut terminal = open(project, &runtime)?;
    terminal.frame_with("knockon")?;
    terminal.settle(Duration::from_millis(600));
    terminal.press("f")?;
    terminal.settle(Duration::from_millis(600));
    let (mut redraws, mut found) = (Vec::new(), Vec::new());
    for _ in 0..ROUNDS {
        for text in TYPED {
            for letter in text.chars() {
                let pressed = terminal.press(&letter.to_string())?;
                redraws.push(terminal.next_frame()? - pressed);
                found.push(terminal.next_frame()? - pressed);
                terminal.settle(Duration::from_millis(30));
            }
            terminal.press("\x15")?;
            terminal.settle(Duration::from_millis(100));
        }
    }
    report.time("Redraw, typing a file name", &redraws, Some(REDRAW_MS));
    report.time("Files that fit on screen", &found, None);
    terminal.press("\x1b")?;
    terminal.settle(Duration::from_millis(100));
    terminal.quit()
}

/// Checks the whole project once, which can take a while.
pub fn measure_problems(project: &Path, report: &mut Report) -> io::Result<()> {
    let mut running = RunningDaemon::start(project, report)?;
    let answer = running.connection.ask(Query::AllProblems)?;
    report.time("Type errors, whole project", &[answer.complete], None);
    let found = answer.responses.iter().map(|response| match response {
        Response::Problems(page) => page.problems.len(),
        _ => 0,
    });
    report.fact("Type errors", found.sum::<usize>());
    let again = lookup(&mut running.connection)?;
    report.time("Symbol search afterwards", &[again], Some(LOOKUP_MS));
    confirm(project, &mut running.connection, report)?;
    running.stop(report)
}

/// Times the project's own TypeScript, which a person has to allow first.
fn confirm(project: &Path, connection: &mut Connection, report: &mut Report) -> io::Result<()> {
    connection.ask(Query::SetTrust { is_allowed: true })?;
    let groups = symbols::pick(project, 1)?;
    let files = vec![groups[0].1[0].file.clone()];
    let answer = connection.ask(Query::Confirm { files })?;
    let Some(Response::Confirmed(confirmed)) = answer.responses.last() else {
        return Err(io::Error::other("the daemon answered something else"));
    };
    if let Some(reason) = &confirmed.reason {
        report.fail(format!("the project's own TypeScript didn't run: {reason}"));
    }
    let name = format!("Own TypeScript {}, one project", confirmed.typescript);
    report.time(&name, &[answer.complete], None);
    Ok(())
}

fn lookup(connection: &mut Connection) -> io::Result<Duration> {
    let text = "service".to_owned();
    Ok(connection.ask(Query::Symbols { text })?.complete)
}
