use std::io;
use std::path::Path;
use std::time::{Duration, Instant};

use crate::git::open;
use crate::interface::{REDRAW_MS, Runtime};
use crate::memory;
use crate::pty::Terminal;
use crate::report::Report;

const STARTS: usize = 20;
const PRESSES: usize = 150;
// None of these is part of a code that moves the cursor or sets a colour.
const LETTERS: [&str; 6] = ["Q", "W", "Z", "X", "V", "Y"];
const LEAVE: &str = "\x07";
const PAUSE: Duration = Duration::from_millis(500);

pub fn measure(project: &Path, report: &mut Report) -> io::Result<()> {
    let mut scripts = Vec::with_capacity(STARTS);
    let mut shells = Vec::with_capacity(STARTS);
    for _ in 0..STARTS {
        let runtime = Runtime::new()?;
        let mut terminal = start(project, &runtime)?;
        let pressed = terminal.press("7")?;
        scripts.push(terminal.frame_with("Scripts")? - pressed);
        terminal.settle(Duration::from_millis(50));
        let pressed = terminal.press("t")?;
        shells.push(terminal.frame_with("$")? - pressed);
        leave(terminal)?;
    }
    report.time("Scripts on screen", &scripts, None);
    report.time("Shell ready for typing", &shells, None);
    let typed = letters(project)?;
    report.time("Letter typed in a shell", &typed, Some(REDRAW_MS));
    flood(project, report)
}

fn start(project: &Path, runtime: &Runtime) -> io::Result<Terminal> {
    let mut terminal = open(project, runtime)?;
    terminal.frame_with("knockon")?;
    terminal.settle(PAUSE);
    Ok(terminal)
}

/// From the key press until the shell's answer is drawn.
fn letters(project: &Path) -> io::Result<Vec<Duration>> {
    let runtime = Runtime::new()?;
    let mut terminal = start(project, &runtime)?;
    terminal.press("7t")?;
    terminal.settle(PAUSE);
    let mut samples = Vec::with_capacity(PRESSES);
    for (index, letter) in LETTERS.iter().cycle().take(PRESSES).enumerate() {
        let pressed = terminal.press(letter)?;
        samples.push(terminal.frame_with(letter)? - pressed);
        if index % 40 == 39 {
            // Starts a new line, before this one gets longer than the screen.
            terminal.press("\x03")?;
            // Until the next prompt, a terminal throws away what is typed.
            terminal.frame_with("$")?;
        }
        terminal.settle(Duration::from_millis(20));
    }
    terminal.press("\x03")?;
    leave(terminal)?;
    Ok(samples)
}

/// A program prints as fast as it can while the user opens and closes the help.
fn flood(project: &Path, report: &mut Report) -> io::Result<()> {
    let runtime = Runtime::new()?;
    let mut terminal = start(project, &runtime)?;
    terminal.press("7t")?;
    terminal.settle(PAUSE);
    // Letters that no other text has at the same place, or they wouldn't be drawn again.
    terminal.press(&format!("yes '{}'\r", "~".repeat(70)))?;
    terminal.settle(PAUSE);
    terminal.press(LEAVE)?;
    terminal.settle(PAUSE);
    let mut samples = Vec::with_capacity(PRESSES);
    for _ in 0..PRESSES {
        let pressed: Instant = terminal.press("?")?;
        samples.push(terminal.frame_with("refresh,")? - pressed);
        terminal.press("\x1b")?;
        terminal.settle(Duration::from_millis(60));
    }
    report.time("Redraw, a program floods", &samples, Some(REDRAW_MS));
    terminal.press("\r\x03")?;
    terminal.settle(PAUSE);
    let megabytes = memory::of_tree(terminal.child.id())?.settled_mb;
    report.fact("Memory after the flood", format!("{megabytes} MB"));
    leave(terminal)
}

/// Ends the shell first, because knockon asks before it stops one.
fn leave(mut terminal: Terminal) -> io::Result<()> {
    terminal.press("exit\r")?;
    terminal.settle(Duration::from_millis(100));
    // The first key after the end only leaves the terminal.
    terminal.press(LEAVE)?;
    terminal.settle(Duration::from_millis(50));
    terminal.quit()
}
