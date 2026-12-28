use std::env;
use std::path::PathBuf;
use std::process::ExitCode;

use arguments::Command;

mod arguments;
mod daemon;
mod engine;
mod interface;
mod launch;
mod project;
mod questions;

const HELP: &str = "\
knockon shows what a change breaks before you commit it.

Usage:
  knockon [FOLDER]          open the project that contains FOLDER
  knockon mcp [FOLDER]      answer a coding agent, which starts this by itself.
                            With --copy-of PROJECT when FOLDER is a worktree of it,
                            so that both share one engine
  knockon daemon [FOLDER]   run the project's engine in this terminal
  knockon --help            show this help
  knockon --version         show the version";

/// The shell can tell a missing answer from bad news.
const NO_ANSWER: u8 = 2;

fn main() -> ExitCode {
    let result = match arguments::parse(env::args_os().skip(1)) {
        Ok(Command::Open(folder)) => open(folder).and_then(|root| interface::run(&root)),
        Ok(Command::Daemon(folder)) => open(folder).and_then(daemon::run),
        Ok(Command::Mcp { folder, copy_of }) => serve_agent(folder, copy_of),
        Ok(Command::Ask(request)) => {
            let answered = open(request.project.clone())
                .and_then(|root| questions::answer(request, root))
                .map_err(|error| eprintln!("knockon: {error}"));
            return answered.unwrap_or(ExitCode::from(NO_ANSWER));
        }
        Ok(Command::Lead(words)) => {
            let error = knockon_run::become_leader(&words);
            let program = words
                .first()
                .map(|word| word.to_string_lossy().into_owned());
            eprintln!("Can't start {}: {error}", program.unwrap_or_default());
            return ExitCode::from(127);
        }
        Ok(Command::Help) => {
            println!("{HELP}\n\n{}", knockon_cli::HELP);
            Ok(())
        }
        Ok(Command::Version) => {
            println!("knockon {}", env!("CARGO_PKG_VERSION"));
            Ok(())
        }
        Err(message) => {
            eprintln!("knockon: {message}\nknockon --help lists what there is");
            return ExitCode::from(NO_ANSWER);
        }
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("knockon: {error}");
            ExitCode::FAILURE
        }
    }
}

fn serve_agent(folder: Option<PathBuf>, copy_of: Option<PathBuf>) -> std::io::Result<()> {
    let project = copy_of
        .map(|project| project::root_of(&project))
        .transpose()?;
    questions::serve_agent(open(folder)?, project.as_deref())
}

fn open(folder: Option<PathBuf>) -> std::io::Result<PathBuf> {
    let folder = match folder {
        Some(folder) => folder,
        None => env::current_dir()?,
    };
    project::root_of(&folder)
}
