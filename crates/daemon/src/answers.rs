use std::mem;
use std::path::PathBuf;

use knockon_engine::{Cancel, CodeEngine, Copied, EngineError, Position, Version};
use knockon_git::Repository;
use knockon_impact::analyse;
use knockon_nest::Nest;
use knockon_protocol::{Location, NestPage, Problem, ProblemsPage, Query, Response, UsagesPage};

use crate::copies::copied;
use crate::error::AnswerError;
use crate::refactors::Refactors;
use crate::state::Shared;

const PAGE_SIZE: usize = 200;

/// Answers one query, in several parts when it is long or takes a while.
pub fn answer(
    shared: &Shared,
    query: Query,
    cancel: &Cancel,
    respond: &impl Fn(Response),
) -> Result<(), AnswerError> {
    let engine = || shared.engine().ok_or(EngineError::NotReady);
    match query {
        Query::Status => {
            let (index, clients) = shared.status();
            let clients = count(clients);
            respond(Response::Status { index, clients });
        }
        Query::Sync => {
            // Edits wait until there is an engine, so there is nothing to sync before.
            engine()?;
            shared.edits.wait().map_err(EngineError::Io)?;
            respond(Response::Synced);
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
        Query::Rename { .. }
        | Query::Move { .. }
        | Query::Signature { .. }
        | Query::ChangeSignature { .. }
        | Query::Undo => {
            let engine = engine()?;
            let repository = Repository::new(shared.root.clone());
            let refactors = &shared.refactors;
            refactors.plan(engine.as_ref(), &repository, query, cancel, respond)?;
        }
        Query::Apply { plan } => {
            let repository = Repository::new(shared.root.clone());
            let applied = shared
                .refactors
                .apply(engine()?.as_ref(), &repository, plan)?;
            respond(Response::Applied(applied));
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
        Query::InCopy { copy, query } => {
            let engine = engine()?;
            let other = Repository::new(copy);
            let engine = copied(
                engine.as_ref(),
                &Repository::new(shared.root.clone()),
                &other,
            )?;
            answer_in_copy(&engine, &other, *query, cancel, respond)?;
        }
        query => {
            let repository = Repository::new(shared.root.clone());
            look_up(engine()?.as_ref(), &repository, query, cancel, respond)?;
        }
    }
    Ok(())
}

/// Nothing that writes, and nothing that runs code of the project.
fn answer_in_copy(
    engine: &Copied<'_>,
    copy: &Repository,
    query: Query,
    cancel: &Cancel,
    respond: &impl Fn(Response),
) -> Result<(), AnswerError> {
    match query {
        Query::Trust => respond(Response::Trust {
            typescript: None,
            is_allowed: None,
        }),
        Query::Rename { .. }
        | Query::Move { .. }
        | Query::Signature { .. }
        | Query::ChangeSignature { .. } => {
            // This forgets the plan with the answer, so nobody can write it into the project.
            let previews = Refactors::new(PathBuf::new());
            previews.plan(engine, copy, query, cancel, respond)?;
        }
        query => look_up(engine, copy, query, cancel, respond)?,
    }
    Ok(())
}

/// Questions that only need the code.
fn look_up(
    engine: &dyn CodeEngine,
    repository: &Repository,
    query: Query,
    cancel: &Cancel,
    respond: &impl Fn(Response),
) -> Result<(), AnswerError> {
    match query {
        Query::Usages { file, line, column } => {
            let locations = engine.usages(&Position { file, line, column }, cancel)?;
            send_usages(&locations, cancel, respond)?;
        }
        Query::Definition { file, line, column } => {
            let locations = engine.definition(&Position { file, line, column }, cancel)?;
            respond(Response::Places { locations });
        }
        Query::Implementations { file, line, column } => {
            let position = Position { file, line, column };
            let locations = engine.implementations(&position, cancel)?;
            respond(Response::Places { locations });
        }
        Query::Describe { file, line, column } => {
            let text = engine.describe(&Position { file, line, column }, cancel)?;
            respond(Response::Description { text });
        }
        Query::Symbols { text } => {
            let found = engine.symbols(&text, cancel)?;
            respond(Response::Symbols {
                symbols: found.symbols,
                is_partial: found.is_partial,
            });
        }
        Query::Outline { file } => {
            let symbols = engine.outline(&file, cancel)?;
            respond(Response::Outline { symbols });
        }
        Query::Problems { files } => {
            send_problems(engine, &files, cancel, respond)?;
        }
        Query::Impact { scope } => {
            analyse(engine, repository, scope, cancel, &|page| {
                respond(Response::Impact(Box::new(page)));
            })?;
        }
        Query::Nest => {
            let now = Version::default();
            let nest = knockon_nest::read(engine, repository, &now, cancel)?;
            send_nest(nest, respond);
        }
        _ => {
            let reason = "this daemon can't answer that question".to_owned();
            return Err(EngineError::Reported(reason).into());
        }
    }
    Ok(())
}

pub fn at(file: PathBuf, line: u32, column: u32) -> Position {
    Position { file, line, column }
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
    engine: &dyn CodeEngine,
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

fn send_nest(nest: Nest, respond: &impl Fn(Response)) {
    let missing = nest.missing();
    let mut modules = nest.modules.into_iter();
    let mut routes = nest.routes.into_iter();
    let mut page = NestPage {
        missing,
        ..NestPage::default()
    };
    loop {
        page.modules = modules.by_ref().take(PAGE_SIZE).collect();
        page.routes = routes.by_ref().take(PAGE_SIZE).collect();
        page.last = modules.len() + routes.len() == 0;
        let is_last = page.last;
        respond(Response::Nest(mem::take(&mut page)));
        if is_last {
            return;
        }
    }
}

fn page(problems: Vec<Problem>, checked: u32, total: u32) -> Response {
    Response::Problems(ProblemsPage {
        problems,
        checked,
        total,
        last: checked >= total,
    })
}

pub fn count(length: usize) -> u32 {
    u32::try_from(length).unwrap_or(u32::MAX)
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use knockon_protocol::NestRoute;

    use super::*;

    fn pages(routes: usize) -> Vec<NestPage> {
        let route = |line| NestRoute {
            method: "GET".to_owned(),
            path: format!("/{line}"),
            own_path: format!("/{line}"),
            handler: "Users.find".to_owned(),
            location: Location {
                file: "/a.ts".into(),
                line,
                column: 1,
            },
            module: None,
            in_app: true,
            guards: Vec::new(),
        };
        let mut nest = Nest::default();
        nest.routes = (1..).map(route).take(routes).collect();
        let pages = RefCell::new(Vec::new());
        send_nest(nest, &|response| match response {
            Response::Nest(page) => pages.borrow_mut().push(page),
            other => panic!("unexpected {other:?}"),
        });
        pages.into_inner()
    }

    #[test]
    fn a_large_app_comes_in_pages() {
        let pages = pages(450);
        let lengths: Vec<_> = pages.iter().map(|page| page.routes.len()).collect();
        assert_eq!(lengths, [200, 200, 50]);
        let last: Vec<_> = pages.iter().map(|page| page.last).collect();
        assert_eq!(last, [false, false, true]);
        assert_eq!(pages[2].routes[49].path, "/450");
    }

    #[test]
    fn a_project_without_nest_still_gets_an_answer() {
        let pages = pages(0);
        assert!(pages.len() == 1 && pages[0].last);
    }
}
