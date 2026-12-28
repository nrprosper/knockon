//! Measures the window: `measure start PROGRAM PROJECT` and `measure task PROGRAM PROJECT PROMPT`.
//! PROGRAM is built with `--features measure`, and for tasks with `driver` too.

use std::error::Error;
use std::io::{BufRead as _, BufReader, Write as _};
use std::path::Path;
use std::process::{Child, ChildStdout, Command, Stdio};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use std::{env, fs, thread};

type Result<T> = std::result::Result<T, Box<dyn Error>>;

const STARTS: usize = 20;
const COLD_STARTS: usize = 5;

fn main() -> Result<()> {
    let words: Vec<_> = env::args().skip(1).collect();
    let words: Vec<_> = words.iter().map(String::as_str).collect();
    match words.as_slice() {
        ["start", program, project] => start(program, project),
        ["task", program, project, prompt] => task(program, project, prompt),
        _ => Err("measure start PROGRAM PROJECT, or measure task PROGRAM PROJECT PROMPT".into()),
    }
}

struct Window {
    program: Child,
    output: BufReader<ChildStdout>,
    started: u128,
}

impl Window {
    fn open(program: &str, project: &str, driver: bool) -> Result<Self> {
        let mut command = Command::new(program);
        command
            .arg(project)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped());
        if driver {
            command.env("GPUI_KIT_DRIVER", "stdin");
        }
        let started = SystemTime::now().duration_since(UNIX_EPOCH)?.as_micros();
        let mut program = command.stderr(Stdio::null()).spawn()?;
        let output = program.stdout.take().ok_or("no output")?;
        Ok(Self {
            program,
            output: BufReader::new(output),
            started,
        })
    }

    fn line(&mut self) -> Result<String> {
        let mut line = String::new();
        if self.output.read_line(&mut line)? == 0 {
            return Err("the window closed".into());
        }
        Ok(line.trim().to_owned())
    }

    /// Milliseconds from the start of the program until something happened.
    fn until(&mut self, moment: &str) -> Result<f64> {
        loop {
            let line = self.line()?;
            let Some(rest) = line.strip_prefix("measure at ") else {
                continue;
            };
            if let Some((at, _)) = rest
                .split_once(' ')
                .filter(|(_, name)| name.starts_with(moment))
            {
                return Ok((at.parse::<u128>()? - self.started) as f64 / 1000.);
            }
        }
    }

    fn until_edited(&mut self) -> Result<f64> {
        loop {
            let line = self.line()?;
            let edited = line
                .strip_prefix("measure at ")
                .and_then(|rest| rest.split_once(" Agent changed "));
            if let Some((at, _)) = edited.filter(|(_, files)| *files != "0") {
                return Ok((at.parse::<u128>()? - self.started) as f64 / 1000.);
            }
        }
    }

    /// Milliseconds since the start of the program.
    fn now(&self) -> Result<f64> {
        let now = SystemTime::now().duration_since(UNIX_EPOCH)?.as_micros();
        Ok((now - self.started) as f64 / 1000.)
    }

    fn order(&mut self, order: &str) -> Result<()> {
        let input = self.program.stdin.as_mut().ok_or("no input")?;
        writeln!(input, "{order}")?;
        Ok(())
    }
}

impl Drop for Window {
    fn drop(&mut self) {
        let _ = self.program.kill();
        let _ = self.program.wait();
    }
}

fn start(program: &str, project: &str) -> Result<()> {
    let mut window = Window::open(program, project, false)?;
    let edits = window.until("Yours changed")?;
    let checked = window.until("Yours checked")?;
    println!("edits shown {edits:.0} ms, checked {checked:.0} ms after the start");
    thread::sleep(Duration::from_secs(3));
    let own = memory(window.program.id())?;
    println!("memory of the window {own} MB");
    drop(window);

    let measure = |times: usize, is_cold: bool| -> Result<Vec<f64>> {
        let mut found = Vec::new();
        for _ in 0..times {
            if is_cold {
                let file = format!("if={program}");
                Command::new("dd")
                    .args([&file, "iflag=nocache", "count=0", "status=none"])
                    .status()?;
            }
            found.push(Window::open(program, project, false)?.until("first frame")?);
        }
        Ok(found)
    };
    report("first frame", measure(STARTS, false)?);
    report(
        "first frame, program not cached",
        measure(COLD_STARTS, true)?,
    );
    Ok(())
}

/// The time from handing out a task until its first edit is checked. Deletes the copy afterwards.
fn task(program: &str, project: &str, prompt: &str) -> Result<()> {
    let mut window = Window::open(program, project, true)?;
    thread::sleep(Duration::from_secs(2));
    window.order(&format!("type {prompt}"))?;
    window.order("key enter")?;
    let sent = window.now()?;
    let copied = window.until("copied")? - sent;
    let edited = window.until_edited()? - sent;
    let checked = window.until("Agent checked")? - sent;
    println!(
        "copied {copied:.0} ms, edit shown {edited:.0} ms, checked {checked:.0} ms after the task"
    );
    for order in [
        "key escape",
        "wait 1500",
        "click id:discard",
        "click id:discard",
        "wait 3000",
        "quit",
    ] {
        window.order(order)?;
    }
    window.program.wait()?;
    Ok(())
}

fn report(name: &str, mut times: Vec<f64>) {
    times.sort_by(f64::total_cmp);
    let at = |part: f64| times[((times.len() - 1) as f64 * part).round() as usize];
    let count = times.len();
    println!(
        "{name}: half {:.1} ms, 95 % {:.1} ms, worst {:.1} ms, {count} times",
        at(0.5),
        at(0.95),
        at(1.0)
    );
}

/// What this process alone uses, with its share of common libraries.
fn memory(process: u32) -> Result<u64> {
    let usage = fs::read_to_string(
        Path::new("/proc")
            .join(process.to_string())
            .join("smaps_rollup"),
    )?;
    let line = usage.lines().find(|line| line.starts_with("Pss:"));
    let kilobytes = line.and_then(|line| line.split_whitespace().nth(1));
    Ok(kilobytes.ok_or("no Pss")?.parse::<u64>()? / 1024)
}
