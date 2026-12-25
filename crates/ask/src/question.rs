use std::path::PathBuf;

use knockon_git::Repository;
use knockon_protocol::{
    Confirmation, ImpactPage, ImpactScope, Location, NestPage, NewParameter, Problem, Query,
    Response,
};

use crate::answer::{Answer, Checked, SecondOpinion, join_impact};
use crate::target::{Found, outline, symbols};
use crate::{AskError, Connection, Project, Target};

const CHECKED: [&str; 6] = ["ts", "tsx", "mts", "cts", "js", "jsx"];

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Question {
    Symbols(String),
    Describe(Target),
    Usages(Target),
    Outline(PathBuf),
    /// Errors in some files. Without any, in those that were edited.
    Problems(Vec<PathBuf>),
    AllProblems,
    Impact(ImpactScope),
    /// The parts of a NestJS app, or only those that mention a text.
    Nest(NestPart, Option<String>),
    Rename(Target, String),
    Move(PathBuf, PathBuf),
    Parameters(Target),
    ChangeParameters(Target, Vec<NewParameter>),
    Undo,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NestPart {
    Routes,
    Modules,
    Providers,
}

/// Answers from the files as they are now, edits of the last moment included.
pub fn ask(
    question: Question,
    project: &Project,
    connection: &mut Connection,
) -> Result<Answer, AskError> {
    connection.ask_once(Query::Sync, |response| {
        (response == Response::Synced).then_some(())
    })?;
    Ok(match question {
        Question::Symbols(text) => {
            let (symbols, is_partial) = symbols(&text, connection)?;
            Answer::Symbols {
                text,
                symbols,
                is_partial,
            }
        }
        Question::Describe(target) => describe(target.find(project, connection)?, connection)?,
        Question::Usages(target) => {
            let symbol = target.find(project, connection)?;
            let mut usages = Vec::new();
            let (file, line, column) = place(&symbol);
            connection.ask(Query::Usages { file, line, column }, &mut |response| {
                if let Response::Usages(page) = response {
                    usages.extend(page.locations);
                }
            })?;
            usages.sort_unstable();
            let declarations = declarations(&symbol, connection)?;
            usages.retain(|usage| !declarations.contains(usage));
            Answer::Usages {
                symbol,
                declarations,
                usages,
            }
        }
        Question::Outline(file) => {
            let file = project.find(&file)?;
            let symbols = outline(&file, connection)?;
            Answer::Outline { file, symbols }
        }
        Question::Problems(files) => problems(&files, project, connection)?,
        Question::AllProblems => {
            let (problems, checked) = check(Query::AllProblems, connection)?;
            Answer::Problems {
                checked,
                problems: Checked::all(problems),
                second_opinion: None,
            }
        }
        Question::Impact(scope) => {
            let impact = impact(Query::Impact { scope }, connection)?.1;
            Answer::Impact { scope, impact }
        }
        Question::Nest(part, words) => nest(part, words, connection)?,
        Question::Rename(target, name) => {
            let (file, line, column) = place(&target.find(project, connection)?);
            let query = Query::Rename {
                file,
                line,
                column,
                name,
            };
            plan(query, connection)?
        }
        Question::Move(from, to) => {
            let (from, to) = (project.find(&from)?, project.place(&to)?);
            plan(Query::Move { from, to }, connection)?
        }
        Question::Parameters(target) => {
            let (file, line, column) = place(&target.find(project, connection)?);
            let query = Query::Signature { file, line, column };
            Answer::Parameters(connection.ask_once(query, |response| match response {
                Response::Signature(signature) => Some(signature),
                _ => None,
            })?)
        }
        Question::ChangeParameters(target, parameters) => {
            let (file, line, column) = place(&target.find(project, connection)?);
            let query = Query::ChangeSignature {
                file,
                line,
                column,
                parameters,
            };
            plan(query, connection)?
        }
        Question::Undo => plan(Query::Undo, connection)?,
    })
}

fn place(symbol: &Found) -> (PathBuf, u32, u32) {
    let at = &symbol.location;
    (at.file.clone(), at.line, at.column)
}

fn declarations(symbol: &Found, connection: &mut Connection) -> Result<Vec<Location>, AskError> {
    let (file, line, column) = place(symbol);
    connection.ask_once(Query::Definition { file, line, column }, places)
}

fn places(response: Response) -> Option<Vec<Location>> {
    match response {
        Response::Places { locations } => Some(locations),
        _ => None,
    }
}

fn describe(symbol: Found, connection: &mut Connection) -> Result<Answer, AskError> {
    let (file, line, column) = place(&symbol);
    let query = Query::Describe { file, line, column };
    let text = connection.ask_once(query, |response| match response {
        Response::Description { text } => Some(text),
        _ => None,
    })?;
    let declarations = declarations(&symbol, connection)?;
    let (file, line, column) = place(&symbol);
    let query = Query::Implementations { file, line, column };
    let mut implementations = connection.ask_once(query, places)?;
    // A class counts as its own implementation, which says nothing new.
    implementations.retain(|at| {
        let is_same = |known: &&Location| known.file == at.file && known.line == at.line;
        !declarations.iter().any(|known| is_same(&known))
    });
    Ok(Answer::Description {
        symbol,
        text,
        declarations,
        implementations,
    })
}

fn problems(
    files: &[PathBuf],
    project: &Project,
    connection: &mut Connection,
) -> Result<Answer, AskError> {
    let files = if files.is_empty() {
        edited_files(project)?
    } else {
        let found = files.iter().map(|file| {
            let found = project.find(file)?;
            if found.is_dir() {
                let reason = format!("{} is a folder, name its files", file.display());
                return Err(AskError::Failed(reason));
            }
            Ok(found)
        });
        found.collect::<Result<Vec<_>, _>>()?
    };
    let query = Query::Problems {
        files: files.clone(),
    };
    let (problems, checked) = check(query, connection)?;
    let confirmation = confirm(files, connection)?;
    let (problems, second_opinion) = match confirmation {
        Some(confirmation) => SecondOpinion::compare(problems, confirmation),
        None => (Checked::all(problems), None),
    };
    Ok(Answer::Problems {
        checked,
        problems,
        second_opinion,
    })
}

fn edited_files(project: &Project) -> Result<Vec<PathBuf>, AskError> {
    let status = Repository::new(project.root.clone()).status()?;
    let paths = status
        .changes
        .into_iter()
        .map(|change| project.root.join(change.path));
    let is_code = |path: &PathBuf| {
        let ending = path.extension().unwrap_or_default();
        CHECKED.iter().any(|known| ending == *known) && path.is_file()
    };
    Ok(paths.filter(is_code).collect())
}

fn check(query: Query, connection: &mut Connection) -> Result<(Vec<Problem>, u32), AskError> {
    let (mut problems, mut checked) = (Vec::new(), 0);
    connection.ask(query, &mut |response| {
        if let Response::Problems(page) = response {
            problems.extend(page.problems);
            checked = page.checked;
        }
    })?;
    problems.sort_unstable();
    problems.dedup();
    Ok((problems, checked))
}

/// Asks the project's own TypeScript too, but only where the user has allowed that before.
fn confirm(
    files: Vec<PathBuf>,
    connection: &mut Connection,
) -> Result<Option<Confirmation>, AskError> {
    let version = connection.ask_once(Query::Trust, |response| match response {
        Response::Trust {
            typescript,
            is_allowed,
        } => Some(typescript.filter(|_| is_allowed == Some(true))),
        _ => None,
    })?;
    let Some(version) = version.filter(|_| !files.is_empty()) else {
        return Ok(None);
    };
    let mut given = connection.ask_once(Query::Confirm { files }, |response| match response {
        Response::Confirmed(confirmation) => Some(confirmation),
        _ => None,
    })?;
    if given.typescript.is_empty() {
        given.typescript = version;
    }
    Ok(Some(given))
}

fn impact(
    query: Query,
    connection: &mut Connection,
) -> Result<(Option<knockon_protocol::Plan>, ImpactPage), AskError> {
    let (mut plan, mut impact) = (None, ImpactPage::default());
    connection.ask(query, &mut |response| match response {
        Response::Plan(found) => plan = Some(found),
        Response::Impact(page) => join_impact(&mut impact, *page),
        _ => {}
    })?;
    // They arrive in the order in which they were found.
    impact
        .problems
        .sort_by(|one, other| one.problem.cmp(&other.problem));
    impact
        .usages
        .sort_by(|one, other| one.location.cmp(&other.location));
    Ok((plan, impact))
}

fn plan(query: Query, connection: &mut Connection) -> Result<Answer, AskError> {
    let (plan, breaks) = impact(query, connection)?;
    let plan = plan.ok_or_else(|| AskError::new("the daemon made no plan"))?;
    Ok(Answer::Plan { plan, breaks })
}

fn nest(
    part: NestPart,
    words: Option<String>,
    connection: &mut Connection,
) -> Result<Answer, AskError> {
    let mut app = NestPage::default();
    connection.ask(Query::Nest, &mut |response| {
        if let Response::Nest(page) = response {
            app.modules.extend(page.modules);
            app.routes.extend(page.routes);
            app.missing.extend(page.missing);
        }
    })?;
    Ok(Answer::nest(part, app, &words.unwrap_or_default()))
}
