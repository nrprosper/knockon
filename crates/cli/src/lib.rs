//! Questions from the command line, answered as text or JSON.

mod arguments;
mod hook;
mod output;

use std::io::{self, IsTerminal, Write};

use knockon_ask::{Answer, AskError, Connection, Project, ask};

pub use arguments::{HELP, Request, is_command, parse};

/// What the program tells the shell.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    Fine,
    /// Something is broken, or a change was not written.
    Bad,
}

pub fn run(
    request: Request,
    project: &Project,
    connection: &mut Connection,
) -> Result<Outcome, AskError> {
    output::wait_until_ready(connection)?;
    let is_json = request.is_json;
    let answer = ask(hook::widen(request.question), project, connection)?;
    if is_json {
        output::print(&format!("{:#}\n", answer.json(project)));
    } else {
        output::print_answer(&answer.text(project, None));
    }
    if let Some(plan) = answer.plan() {
        return confirm(&answer, plan, project, is_json, connection);
    }
    Ok(if answer.is_bad_news() {
        Outcome::Bad
    } else {
        Outcome::Fine
    })
}

/// Writes a plan after a yes. Only a person at a terminal can give one.
fn confirm(
    answer: &Answer,
    plan: u64,
    project: &Project,
    is_json: bool,
    connection: &mut Connection,
) -> Result<Outcome, AskError> {
    if is_json || !io::stdin().is_terminal() || !io::stdout().is_terminal() {
        eprintln!("Nothing was written. Run this in a terminal without --json to confirm it.");
        return Ok(Outcome::Bad);
    }
    let text = answer.text(project, None);
    let summary = text.lines().take(2).collect::<Vec<_>>().join(". ");
    print!("\n{summary}.\nWrite it? y or n: ");
    let _ = io::stdout().flush();
    let mut said = String::new();
    let _ = io::stdin().read_line(&mut said);
    if !matches!(said.trim(), "y" | "Y" | "yes") {
        println!("Nothing was written.");
        return Ok(Outcome::Bad);
    }
    let applied = connection.apply(plan)?;
    let files = applied.files;
    println!(
        "Done: {} ({files} files). Undo it with: knockon undo",
        applied.title
    );
    Ok(Outcome::Fine)
}
