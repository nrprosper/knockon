use std::fs::File;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;
use std::{env, fs, io};

use knockon_protocol::Endpoint;
use rustix::fs::{Advice, fadvise};

use crate::binary;
use crate::connection::stop_daemon;
use crate::fake_daemon::{self, Behaviour};
use crate::pty::Terminal;
use crate::report::Report;

const FIRST_FRAME_MS: f64 = 50.0;
pub const REDRAW_MS: f64 = 16.0;
const STARTS: usize = 40;
const PRESSES: usize = 200;

pub fn measure(project: &Path, report: &mut Report) -> io::Result<()> {
    for (name, evicted) in [
        ("First frame, cold daemon", false),
        ("First frame, nothing cached", true),
    ] {
        let samples: io::Result<Vec<_>> =
            (0..STARTS).map(|_| first_frame(project, evicted)).collect();
        report.time(name, &samples?, Some(FIRST_FRAME_MS));
    }
    for (name, behaviour) in [
        ("Redraw, daemon quiet", Behaviour::Quiet),
        ("Redraw, daemon floods", Behaviour::Floods),
        ("Redraw, daemon hangs", Behaviour::Hangs),
        ("Redraw, daemon crashed", Behaviour::Crashes),
        ("Redraw, daemon slow", Behaviour::AnswersSlowly),
    ] {
        report.time(name, &redraws(project, behaviour)?, Some(REDRAW_MS));
    }
    Ok(())
}

fn first_frame(project: &Path, evicted: bool) -> io::Result<Duration> {
    let binary = binary()?;
    if evicted {
        let file = File::open(&binary)?;
        file.sync_all()?;
        fadvise(&file, 0, None, Advice::DontNeed)?;
    }
    let runtime = Runtime::new()?;
    let mut terminal = Terminal::start(&mut command(&binary, project, &runtime))?;
    let shown = terminal.frame_with("knockon")? - terminal.started;
    terminal.frame_with("ready")?;
    terminal.quit()?;
    stop_daemon(&Endpoint::new(&runtime.0, project))?;
    Ok(shown)
}

fn redraws(project: &Path, behaviour: Behaviour) -> io::Result<Vec<Duration>> {
    let runtime = Runtime::new()?;
    fake_daemon::start(&Endpoint::new(&runtime.0, project), project, behaviour)?;
    let mut terminal = Terminal::start(&mut command(&binary()?, project, &runtime))?;
    terminal.frame_with("knockon")?;
    terminal.settle(Duration::from_millis(100));

    let mut samples = Vec::with_capacity(PRESSES);
    for _ in 0..PRESSES {
        let pressed = terminal.press("?")?;
        samples.push(terminal.frame_with("Keys")? - pressed);
        terminal.press("?")?;
        terminal.settle(Duration::from_millis(8));
    }
    terminal.quit()?;
    Ok(samples)
}

pub fn command(binary: &Path, project: &Path, runtime: &Runtime) -> Command {
    let mut command = Command::new(binary);
    command.arg(project).env("XDG_RUNTIME_DIR", &runtime.0);
    command
}

/// A private runtime directory, so benchmarks never meet a real daemon.
pub struct Runtime(pub PathBuf);

impl Runtime {
    pub fn new() -> io::Result<Self> {
        use std::sync::atomic::{AtomicU32, Ordering};
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let number = NEXT.fetch_add(1, Ordering::Relaxed);
        let directory =
            env::temp_dir().join(format!("knockon-bench-{}-{number}", std::process::id()));
        fs::create_dir_all(&directory)?;
        Ok(Self(directory))
    }
}

impl Drop for Runtime {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
