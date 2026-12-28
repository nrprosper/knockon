use std::io;
use std::path::Path;
use std::time::Duration;

use knockon_protocol::{Query, Response};

use crate::connection::{Connection, RunningDaemon};
use crate::report::Report;
use crate::symbols::{self, Symbol};

const USAGES_MS: f64 = 200.0;
const SYMBOLS: usize = 8;
const ROUNDS: usize = 15;

pub fn measure(project: &Path, report: &mut Report) -> io::Result<()> {
    let groups = symbols::pick(project, SYMBOLS)?;
    let mut running = RunningDaemon::start(project, report)?;
    let connection = &mut running.connection;

    let (_, first, _) = usages(connection, &groups[0].1[0])?;
    report.time("First query after indexing", &[first], None);
    for (name, symbols) in &groups {
        let mut totals = Vec::new();
        for symbol in symbols {
            totals.push(usages(connection, symbol)?.2);
        }
        let (mut first_page, mut complete) = (Vec::new(), Vec::new());
        for _ in 0..ROUNDS {
            for (symbol, total) in symbols.iter().zip(&totals) {
                let (page, all, found) = usages(connection, symbol)?;
                if found != *total {
                    let place = format!("{}:{}", symbol.file.display(), symbol.line);
                    report.fail(format!("{place} had {total} usages, then {found}"));
                }
                first_page.push(page);
                complete.push(all);
            }
        }
        report.time(&format!("Usages, {name}, first page"), &first_page, None);
        report.time(
            &format!("Usages, {name}, complete"),
            &complete,
            Some(USAGES_MS),
        );
        report.fact(
            &format!("Most usages, {name}"),
            totals.iter().max().unwrap_or(&0),
        );
    }

    running.stop(report)
}

/// Returns the time to the first page, the time to the last one, and the number of usages.
fn usages(connection: &mut Connection, symbol: &Symbol) -> io::Result<(Duration, Duration, u32)> {
    let answer =
        connection.ask(symbol.ask(|file, line, column| Query::Usages { file, line, column }))?;
    match answer.responses.last() {
        Some(Response::Usages(page)) => Ok((answer.first, answer.complete, page.total)),
        _ => Err(io::Error::other("the daemon answered something else")),
    }
}
