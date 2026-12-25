//! Agents that work in copies and share the engine of the project.

use std::cell::Cell;
use std::io;
use std::path::Path;
use std::time::Instant;

use knockon_git::{Copy, Repository};
use knockon_protocol::Query;

use crate::connection::{Answer, Connection, RunningDaemon};
use crate::edits::Edited;
use crate::impact::{CANDIDATES, UNCOMMITTED, measure_edits};
use crate::report::Report;
use crate::symbols::{self, Symbol};

const COPIES: usize = 3;

/// The same edits as in `impact`, each in another copy. The project itself stays as it is.
pub fn measure(project: &Path, report: &mut Report) -> io::Result<()> {
    let repository = Repository::new(project.to_owned());
    let mut copies = Vec::new();
    let mut times = Vec::new();
    let result = (0..COPIES)
        .try_for_each(|number| {
            let folder = project.with_extension(format!("copy-{number}-{}", std::process::id()));
            let started = Instant::now();
            copies.push(repository.copy_to(&folder).map_err(io::Error::other)?);
            times.push(started.elapsed());
            Ok(())
        })
        .and_then(|()| {
            report.time("Making a copy", &times, None);
            measure_in(project, &copies, report)
        });
    for copy in copies {
        copy.delete().map_err(io::Error::other)?;
    }
    result
}

fn measure_in(project: &Path, copies: &[Copy], report: &mut Report) -> io::Result<()> {
    let groups = symbols::pick(project, CANDIDATES)?;
    let mut running = RunningDaemon::start(project, report)?;
    let turn = Cell::new(0);
    let ask_about = |symbol: &Symbol, text: &str, connection: &mut Connection| {
        let copy = copies[turn.replace(turn.get() + 1) % copies.len()].root();
        let file = symbol.file.strip_prefix(project);
        let file = copy.join(file.map_err(io::Error::other)?);
        let _edited = Edited::new(&file, text)?;
        about(copy, connection)
    };
    measure_edits(&groups, &ask_about, &mut running.connection, report)?;
    running.stop(report)
}

fn about(copy: &Path, connection: &mut Connection) -> io::Result<Answer> {
    connection.ask(Query::InCopy {
        copy: copy.to_owned(),
        query: Box::new(UNCOMMITTED),
    })
}
