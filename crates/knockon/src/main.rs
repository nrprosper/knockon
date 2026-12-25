use std::env;
use std::path::PathBuf;
use std::process::ExitCode;

use arguments::Command;

mod arguments;
mod daemon;
mod engine;
mod interface;
mod project;

const HELP: &str = "\
knockon shows what a change breaks before you commit it.

Usage:
  knockon [FOLDER]          open the project that contains FOLDER
  knockon daemon [FOLDER]   run the project's engine in this terminal
  knockon --help            show this help
  knockon --version         show the version";

fn main() -> ExitCode {
    let result = match arguments::parse(env::args_os().skip(1)) {
        Ok(Command::Open(folder)) => open(folder).and_then(|root| interface::run(&root)),
        Ok(Command::Daemon(folder)) => open(folder).and_then(daemon::run),
        Ok(Command::Lead(words)) => {
            let error = knockon_run::become_leader(&words);
            let program = words
                .first()
                .map(|word| word.to_string_lossy().into_owned());
            eprintln!("Can't start {}: {error}", program.unwrap_or_default());
            return ExitCode::from(127);
        }
        Ok(Command::Help) => {
            println!("{HELP}");
            Ok(())
        }
        Ok(Command::Version) => {
            println!("knockon {}", env!("CARGO_PKG_VERSION"));
            Ok(())
        }
        Err(message) => {
            eprintln!("knockon: {message}\n\n{HELP}");
            return ExitCode::from(2);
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

fn open(folder: Option<PathBuf>) -> std::io::Result<PathBuf> {
    let folder = match folder {
        Some(folder) => folder,
        None => env::current_dir()?,
    };
    project::root_of(&folder)
}
