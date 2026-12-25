//! Measures the performance targets against the real binary.

mod agents;
mod code;
mod connection;
mod copies;
mod disk;
mod edits;
mod fake_daemon;
mod git;
mod impact;
mod interface;
mod memory;
mod nest;
mod pty;
mod refactor;
mod report;
mod run;
mod symbols;
mod usages;

use std::path::PathBuf;
use std::process::ExitCode;
use std::{env, io};

use report::Report;

const HELP: &str = "Usage: knockon-bench <ui | git | usages | code | problems | impact | copies | nest | refactor | run | agents> <PROJECT> [--json FILE]";

fn main() -> ExitCode {
    match run() {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::FAILURE,
        Err(error) => {
            eprintln!("knockon-bench: {error}");
            ExitCode::from(2)
        }
    }
}

fn run() -> io::Result<bool> {
    let arguments: Vec<_> = env::args().skip(1).collect();
    let (what, project, json) = match arguments.as_slice() {
        [what, project] => (what, project, None),
        [what, project, flag, file] if flag == "--json" => (what, project, Some(file)),
        _ => return Err(io::Error::other(HELP)),
    };
    let project = PathBuf::from(project).canonicalize()?;
    if !project.join(".git").exists() {
        return Err(io::Error::other(
            "the project must be the root of a Git repository",
        ));
    }
    let mut report = Report::default();
    match what.as_str() {
        "ui" => interface::measure(&project, &mut report)?,
        "git" => git::measure(&project, &mut report)?,
        "code" => code::measure(&project, &mut report)?,
        "impact" => impact::measure(&project, &mut report)?,
        "copies" => copies::measure(&project, &mut report)?,
        "nest" => nest::measure(&project, &mut report)?,
        "refactor" => refactor::measure(&project, &mut report)?,
        "agents" => agents::measure(&project, &mut report)?,
        "run" => run::measure(&project, &mut report)?,
        "problems" => code::measure_problems(&project, &mut report)?,
        "usages" => usages::measure(&project, &mut report)?,
        _ => return Err(io::Error::other(HELP)),
    }
    report.print();
    if let Some(file) = json {
        std::fs::write(file, report.to_json())?;
    }
    Ok(report.passed())
}

pub fn binary() -> io::Result<PathBuf> {
    let binary = env::current_exe()?.with_file_name("knockon");
    if binary.is_file() {
        Ok(binary)
    } else {
        Err(io::Error::other("build knockon first"))
    }
}
