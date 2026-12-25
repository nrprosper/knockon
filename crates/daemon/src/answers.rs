use std::path::PathBuf;
use std::sync::Arc;

use knockon_engine::{Cancel, CodeEngine, EngineError, Position};
use knockon_git::Repository;
use knockon_impact::{ImpactError, analyse};
use knockon_protocol::{Location, Problem, ProblemsPage, Query, Response, UsagesPage};

use crate::state::Shared;

const PAGE_SIZE: usize = 200;

/// Answers one query, in several parts when it is long or takes a while.
pub fn answer(
    shared: &Shared,
    query: Query,
    cancel: &Cancel,
    respond: &impl Fn(Response),
) -> Result<(), ImpactError> {
    let engine = || shared.engine().ok_or(EngineError::NotReady);
    match query {
        Query::Status => {
            let (index, clients) = shared.status();
            let clients = count(clients);
            respond(Response::Status { index, clients });
        }
        Query::Usages { file, line, column } => {
            let position = Position { file, line, column };
            let locations = engine()?.usages(&position, cancel)?;
            send_usages(&locations, cancel, respond)?;
        }
        Query::Definition { file, line, column } => {
            let locations = engine()?.definition(&Position { file, line, column }, cancel)?;
            respond(Response::Places { locations });
        }
        Query::Implementations { file, line, column } => {
            let position = Position { file, line, column };
            let locations = engine()?.implementations(&position, cancel)?;
            respond(Response::Places { locations });
        }
        Query::Describe { file, line, column } => {
            let text = engine()?.describe(&Position { file, line, column }, cancel)?;
            respond(Response::Description { text });
        }
        Query::Symbols { text } => {
            let found = engine()?.symbols(&text, cancel)?;
            respond(Response::Symbols {
                symbols: found.symbols,
                is_partial: found.is_partial,
            });
        }
        Query::Outline { file } => {
            let symbols = engine()?.outline(&file, cancel)?;
            respond(Response::Outline { symbols });
        }
        Query::Problems { files } => {
            send_problems(&engine()?, &files, cancel, respond)?;
        }
        Query::AllProblems => {
            engine()?.all_problems(cancel, &mut |problems, checked, total| {
                respond(page(problems, checked, total));
            })?;
        }
        Query::Confirm { files } => {
            if shared.trust.is_allowed() != Some(true) {
                return Err(EngineError::NotAllowed.into());
            }
            respond(Response::Confirmed(engine()?.confirm(&files, cancel)?));
        }
        Query::Impact { scope } => {
            let engine = engine()?;
            let repository = Repository::new(shared.root.clone());
            return analyse(engine.as_ref(), &repository, scope, cancel, &|page| {
                respond(Response::Impact(page));
            });
        }
        Query::Trust => respond(Response::Trust {
            typescript: engine()?.other_typescript(),
            is_allowed: shared.trust.is_allowed(),
        }),
        Query::SetTrust { is_allowed } => {
            shared.trust.set(is_allowed).map_err(EngineError::Io)?;
            respond(Response::Trust {
                typescript: engine()?.other_typescript(),
                is_allowed: Some(is_allowed),
            });
        }
        Query::Unknown => {
            let reason = "this daemon is older than the program that asks".to_owned();
            return Err(EngineError::Reported(reason).into());
        }
    }
    Ok(())
}

fn send_usages(
    locations: &[Location],
    cancel: &Cancel,
    respond: &impl Fn(Response),
) -> Result<(), EngineError> {
    let total = count(locations.len());
    let mut rest = locations;
    loop {
        let (page, later) = rest.split_at(rest.len().min(PAGE_SIZE));
        respond(Response::Usages(UsagesPage {
            locations: page.to_vec(),
            total,
            last: later.is_empty(),
        }));
        if later.is_empty() {
            return Ok(());
        }
        if cancel.is_cancelled() {
            return Err(EngineError::Cancelled);
        }
        rest = later;
    }
}

fn send_problems(
    engine: &Arc<dyn CodeEngine>,
    files: &[PathBuf],
    cancel: &Cancel,
    respond: &impl Fn(Response),
) -> Result<(), EngineError> {
    let total = count(files.len());
    if files.is_empty() {
        respond(page(Vec::new(), 0, 0));
    }
    for (done, file) in files.iter().enumerate() {
        let mut problems = engine.problems(file, cancel)?;
        problems.sort_unstable();
        respond(page(problems, count(done) + 1, total));
    }
    Ok(())
}

fn page(problems: Vec<Problem>, checked: u32, total: u32) -> Response {
    Response::Problems(ProblemsPage {
        problems,
        checked,
        total,
        last: checked >= total,
    })
}

fn count(length: usize) -> u32 {
    u32::try_from(length).unwrap_or(u32::MAX)
}
