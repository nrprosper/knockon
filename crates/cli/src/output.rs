use std::env;
use std::io::{self, IsTerminal, Write};

use knockon_ask::{AskError, Connection};

const GREEN: &str = "\x1b[32m";
const RED: &str = "\x1b[31m";
const PLAIN: &str = "\x1b[0m";
const CLEAR_LINE: &str = "\r\x1b[K";

/// Reading a large project takes a while the first time, so a terminal shows how far it is.
pub fn wait_until_ready(connection: &Connection) -> Result<(), AskError> {
    let mut errors = io::stderr();
    let is_shown = errors.is_terminal();
    let mut has_written = false;
    let result = connection.wait_until_ready(&mut |done, total| {
        if is_shown && total > 0 {
            let _ = write!(errors, "{CLEAR_LINE}Reading the project, {done} of {total}");
            let _ = errors.flush();
            has_written = true;
        }
    });
    if has_written {
        let _ = write!(io::stderr(), "{CLEAR_LINE}");
    }
    result
}

pub fn print_answer(text: &str) {
    if !io::stdout().is_terminal() || env::var_os("NO_COLOR").is_some_and(|set| !set.is_empty()) {
        return print(text);
    }
    let mut colored = String::with_capacity(text.len());
    let mut is_patch = false;
    for line in text.lines() {
        is_patch |= line.starts_with("diff --git ");
        let color = match line.as_bytes().first() {
            Some(b'+') if is_patch => GREEN,
            Some(b'-') if is_patch => RED,
            _ => "",
        };
        let end = if color.is_empty() { "" } else { PLAIN };
        colored.extend([color, line, end, "\n"]);
    }
    print(&colored);
}

/// Whoever reads may stop early, as `head` does.
pub fn print(text: &str) {
    let mut output = io::stdout().lock();
    let _ = output
        .write_all(text.as_bytes())
        .and_then(|()| output.flush());
}
