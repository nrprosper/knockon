use std::path::{Path, PathBuf};
use std::time::Duration;
use std::{fs, io};

use knockon_protocol::{NestPage, Query, Response};

use crate::connection::{Answer, Connection, RunningDaemon};
use crate::edits::{Edited, refuse_edits};
use crate::report::Report;

const AGAIN: usize = 10;
const EDITS: usize = 10;

/// Reads the app, then again after edits to its controllers and modules, which are put back.
pub fn measure(project: &Path, report: &mut Report) -> io::Result<()> {
    refuse_edits(project)?;
    let mut running = RunningDaemon::start(project, report)?;
    let connection = &mut running.connection;

    let first = connection.ask(Query::Nest)?;
    let app = whole(&first);
    report.time("First read after indexing", &[first.complete], None);
    let mut again = Vec::new();
    for _ in 0..AGAIN {
        again.push(connection.ask(Query::Nest)?.complete);
    }
    report.time("Read again, nothing changed", &again, None);

    let mut edited = Vec::new();
    for file in spread(&app) {
        let (time, after) = ask_about(&file, connection)?;
        if after != app {
            report.fail(format!(
                "a comment in {} changed the answer",
                file.display()
            ));
        }
        edited.push(time);
    }
    if !edited.is_empty() {
        report.time("Read after an edit", &edited, None);
    }
    let providers: usize = app
        .modules
        .iter()
        .map(|module| module.providers.len())
        .sum();
    for (name, number) in [
        ("Modules", app.modules.len()),
        ("Providers", providers),
        ("Routes", app.routes.len()),
        ("Missing providers", app.missing.len()),
    ] {
        report.fact(name, number);
    }
    running.stop(report)
}

fn ask_about(file: &Path, connection: &mut Connection) -> io::Result<(Duration, NestPage)> {
    let text = fs::read_to_string(file)?;
    let edited = Edited::new(file, &format!("{text}// Edited.\n"))?;
    connection.wait_for_change()?;
    let answer = connection.ask(Query::Nest)?;
    drop(edited);
    connection.wait_for_change()?;
    Ok((answer.complete, whole(&answer)))
}

fn whole(answer: &Answer) -> NestPage {
    let mut app = NestPage::default();
    for response in &answer.responses {
        if let Response::Nest(page) = response {
            app.modules.extend(page.modules.iter().cloned());
            app.routes.extend(page.routes.iter().cloned());
            app.missing.extend(page.missing.iter().cloned());
        }
    }
    app
}

/// Some files of the app, taken evenly from all of them.
fn spread(app: &NestPage) -> Vec<PathBuf> {
    let modules = app.modules.iter().map(|module| &module.location.file);
    let routes = app.routes.iter().map(|route| &route.location.file);
    let mut files: Vec<_> = modules.chain(routes).cloned().collect();
    files.sort();
    files.dedup();
    let step = files.len().div_ceil(EDITS).max(1);
    files.into_iter().step_by(step).collect()
}
