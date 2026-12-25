use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

const TAB_WIDTH: usize = 4;

const MINUTE: i64 = 60;
const HOUR: i64 = 60 * MINUTE;
const DAY: i64 = 24 * HOUR;

/// Text that is safe to draw: tabs become spaces and control codes become dots.
pub fn printable(bytes: &[u8]) -> String {
    let mut text = String::with_capacity(bytes.len());
    let mut column = 0;
    for letter in String::from_utf8_lossy(bytes).chars() {
        if letter == '\t' {
            let end = next_tab_stop(column);
            text.extend(std::iter::repeat_n(' ', end - column));
            column = end;
            continue;
        }
        if letter == '\r' {
            continue;
        }
        text.push(if letter.is_control() { '·' } else { letter });
        column += 1;
    }
    text
}

pub fn next_tab_stop(column: usize) -> usize {
    (column / TAB_WIDTH + 1) * TAB_WIDTH
}

pub fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .ok()
        .and_then(|elapsed| i64::try_from(elapsed.as_secs()).ok())
        .unwrap_or(0)
}

/// A short age, such as `5m`, `3h`, `2d`, `6w` or `4y`.
pub fn age(time: i64, now: i64) -> String {
    let seconds = (now - time).max(0);
    let (count, unit) = match seconds {
        ..MINUTE => return "now".to_owned(),
        MINUTE..HOUR => (seconds / MINUTE, "m"),
        HOUR..DAY => (seconds / HOUR, "h"),
        _ => match seconds / DAY {
            days @ ..14 => (days, "d"),
            days @ ..365 => (days / 7, "w"),
            days => (days / 365, "y"),
        },
    };
    format!("{count}{unit}")
}

/// The end of a path. Folders often say more than the file, as in `users/services/users.ts`.
pub fn short_name(root: &Path, file: &Path) -> String {
    let path = short_path(root, file);
    let mut slashes = path.rmatch_indices('/');
    let start = slashes.nth(2).map_or(0, |(at, _)| at + 1);
    path[start..].to_owned()
}

/// A path as people write it: from the project's folder, or from the package it belongs to.
pub fn short_path(root: &Path, file: &Path) -> String {
    let path = file.strip_prefix(root).unwrap_or(file);
    let text = printable(path.as_os_str().as_encoded_bytes());
    match text.rsplit_once("node_modules/") {
        Some((_, package)) => package.to_owned(),
        None => text,
    }
}

/// Changes a path if it is, or is inside, something that was moved.
pub fn follow(path: &mut PathBuf, from: &Path, to: &Path) {
    if let Ok(rest) = path.strip_prefix(from) {
        *path = if rest.as_os_str().is_empty() {
            to.to_owned()
        } else {
            to.join(rest)
        };
    }
}

pub fn count(number: usize, one: &str) -> String {
    let plural = if number == 1 { "" } else { "s" };
    format!("{number} {one}{plural}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn control_codes_never_reach_the_terminal() {
        assert_eq!(printable(b"a\tb\x1b[31m\r"), "a   b·[31m");
        assert_eq!(printable(b"\t\xff"), "    \u{fffd}");
    }

    #[test]
    fn ages_stay_short() {
        for (seconds, wanted) in [
            (-5, "now"),
            (59, "now"),
            (60, "1m"),
            (2 * HOUR, "2h"),
            (13 * DAY, "13d"),
            (14 * DAY, "2w"),
            (800 * DAY, "2y"),
        ] {
            assert_eq!(age(0, seconds), wanted);
        }
    }
}
