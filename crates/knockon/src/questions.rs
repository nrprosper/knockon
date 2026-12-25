use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::{env, io};

use knockon_ask::{Connection, Project};
use knockon_cli::{Outcome, Request};
use knockon_mcp::Daemon;

use crate::launch::daemon_of;

/// Answers one question for a person or a script.
pub fn answer(request: Request, root: PathBuf) -> io::Result<ExitCode> {
    let base = match &request.project {
        Some(folder) => folder.canonicalize()?,
        None => env::current_dir()?.canonicalize()?,
    };
    let mut connection = connect(&root, "cli");
    let project = Project { root, base };
    match knockon_cli::run(request, &project, &mut connection) {
        Ok(Outcome::Fine) => Ok(ExitCode::SUCCESS),
        Ok(Outcome::Bad) => Ok(ExitCode::from(1)),
        Err(error) => Err(io::Error::other(error.to_string())),
    }
}

/// Answers a coding agent until it closes the input. In a copy, it asks the project's daemon.
pub fn serve_agent(root: PathBuf, project_of_copy: Option<&Path>) -> io::Result<()> {
    let project = Project {
        base: root.clone(),
        root,
    };
    let connect = |daemon| match project_of_copy {
        Some(original) if daemon == Daemon::Usual => {
            connect(original, "mcp").about_copy(project.root.clone())
        }
        _ => connect(&project.root, "mcp"),
    };
    knockon_mcp::serve(&project, io::stdin().lock(), io::stdout(), connect)
}

fn connect(root: &Path, name: &str) -> Connection {
    let (endpoint, launch) = daemon_of(root);
    Connection::open(endpoint, name, launch)
}
