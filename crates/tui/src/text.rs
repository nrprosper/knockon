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
            let spaces = TAB_WIDTH - column % TAB_WIDTH;
            text.extend(std::iter::repeat_n(' ', spaces));
            column += spaces;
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
