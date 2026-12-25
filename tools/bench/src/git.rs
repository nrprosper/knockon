use std::fs::File;
use std::io::{self, BufWriter, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};
use std::{env, fs};

use knockon_protocol::Endpoint;

use crate::binary;
use crate::fake_daemon::{self, Behaviour};
use crate::interface::{REDRAW_MS, Runtime, command};
use crate::pty::Terminal;
use crate::report::Report;

const STARTS: usize = 20;
const PRESSES: usize = 150;
const LINES: usize = 10_000;
const COMMITS: usize = 10_000;

// Whatever the project's state is, one of these is on screen once Git has answered.
const ANSWERS: [&str; 5] = ["Noth", "Conflicts", "Staged", "Changes", "New files"];

pub fn measure(project: &Path, report: &mut Report) -> io::Result<()> {
    let starts: io::Result<Vec<_>> = (0..STARTS).map(|_| changed_files(project)).collect();
    report.time("Changed files on screen", &starts?, None);

    let large = LargeProject::create()?;
    let diff = redraws(&large.0, &["\t"], &["j", "\x04", "n"])?;
    report.time("Redraw, 10,000-line diff", &diff, Some(REDRAW_MS));
    let history = redraws(&large.0, &["2"], &["j", "\x04", "G"])?;
    report.time("Redraw, 10,000 commits", &history, Some(REDRAW_MS));
    let code = redraws(&large.0, &["f", "\r"], &["j", "\x04", "l", "L"])?;
    report.time("Redraw, 10,000 lines of code", &code, Some(REDRAW_MS));
    Ok(())
}

fn changed_files(project: &Path) -> io::Result<Duration> {
    let runtime = Runtime::new()?;
    let mut terminal = open(project, &runtime)?;
    terminal.frame_with("knockon")?;
    let shown = terminal.frame_with_any(&ANSWERS)? - terminal.started;
    terminal.quit()?;
    Ok(shown)
}

/// Times each key press after pressing `before` to get to a screen.
pub fn redraws(project: &Path, before: &[&str], keys: &[&str]) -> io::Result<Vec<Duration>> {
    let runtime = Runtime::new()?;
    let mut terminal = open(project, &runtime)?;
    terminal.frame_with("knockon")?;
    terminal.settle(Duration::from_millis(600));
    for key in before {
        terminal.press(key)?;
        terminal.settle(Duration::from_millis(600));
    }
    let mut samples = Vec::with_capacity(PRESSES);
    for key in keys.iter().cycle().take(PRESSES) {
        let pressed: Instant = terminal.press(key)?;
        samples.push(terminal.next_frame()? - pressed);
        // Moving in the history also loads a commit, which draws again.
        terminal.settle(Duration::from_millis(40));
    }
    terminal.quit()?;
    Ok(samples)
}

pub fn open(project: &Path, runtime: &Runtime) -> io::Result<Terminal> {
    let endpoint = Endpoint::new(&runtime.0, project);
    fake_daemon::start(&endpoint, project, Behaviour::Quiet)?;
    Terminal::start(&mut command(&binary()?, project, runtime))
}

/// A made-up repository with a long history and one file that changed completely.
struct LargeProject(PathBuf);

impl LargeProject {
    fn create() -> io::Result<Self> {
        let root = env::temp_dir().join(format!("knockon-bench-git-{}", std::process::id()));
        fs::create_dir_all(&root)?;
        let project = Self(root.canonicalize()?);
        project.git(&["init", "--quiet", "--initial-branch=main"], Stdio::null())?;

        let script = project.0.join(".git/history");
        let mut history = BufWriter::new(File::create(&script)?);
        for number in 0..COMMITS {
            write!(
                history,
                "commit refs/heads/main\ncommitter Ada <ada@example.com> {} +0000\ndata <<END\nchange {number}\nEND\n",
                1_600_000_000 + number
            )?;
            if number == 0 {
                write!(
                    history,
                    "M 100644 inline large.ts\ndata <<END\n{}END\n",
                    lines("old")
                )?;
            }
            writeln!(history)?;
        }
        history.flush()?;
        project.git(&["fast-import", "--quiet"], File::open(&script)?.into())?;
        project.git(&["reset", "--quiet"], Stdio::null())?;
        fs::write(project.0.join("large.ts"), lines("new"))?;
        Ok(project)
    }

    fn git(&self, arguments: &[&str], input: Stdio) -> io::Result<()> {
        let mut command = Command::new("git");
        command.arg("-C").arg(&self.0).args(arguments).stdin(input);
        // Without an address, Git looks for one in the network.
        command.env("EMAIL", "ada@example.com");
        if command.status()?.success() {
            Ok(())
        } else {
            Err(io::Error::other(format!("git {arguments:?} failed")))
        }
    }
}

impl Drop for LargeProject {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

// Every tenth line stays, so the diff has many hunks.
fn lines(kind: &str) -> String {
    let line = |number: usize| {
        if number.is_multiple_of(10) {
            format!("export const same{number} = {number};\n")
        } else {
            format!("export const {kind}{number} = compute({number}, 'some text');\n")
        }
    };
    (0..LINES).map(line).collect()
}
