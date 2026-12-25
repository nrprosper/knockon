use std::collections::HashMap;
use std::ops::Range;

use crate::Declaration;

/// How the lines of a file moved between two versions.
#[derive(Clone, Debug)]
pub struct Lines(pub Vec<(Range<u32>, Range<u32>)>);

impl Lines {
    /// Where an old line is now, or nothing when it was replaced.
    pub fn forward(&self, line: u32) -> Option<u32> {
        moved(self.0.iter().map(|(old, new)| (old, new)), line)
    }

    /// Where a new line was before, or nothing when it is new.
    pub fn back(&self, line: u32) -> Option<u32> {
        moved(self.0.iter().map(|(old, new)| (new, old)), line)
    }
}

fn moved<'a>(
    replaced: impl Iterator<Item = (&'a Range<u32>, &'a Range<u32>)>,
    line: u32,
) -> Option<u32> {
    let mut moved = line;
    for (from, to) in replaced {
        if from.contains(&line) {
            return None;
        }
        if from.end > line {
            break;
        }
        moved = moved + (to.end - to.start) - (from.end - from.start);
    }
    Some(moved)
}

/// A name for each symbol that stays the same while the code around it changes.
pub fn keys(declarations: &[Declaration]) -> Vec<String> {
    let mut seen: HashMap<String, u32> = HashMap::new();
    let mut above: Vec<String> = Vec::new();
    let mut keys = Vec::with_capacity(declarations.len());
    for declaration in declarations {
        let symbol = &declaration.symbol;
        above.truncate(symbol.depth as usize);
        let mut key = match above.last() {
            Some(parent) => format!("{parent}.{}", symbol.name),
            None => symbol.name.clone(),
        };
        // Overloads and merged interfaces share a name.
        let count = seen.entry(key.clone()).or_default();
        *count += 1;
        if *count > 1 {
            key = format!("{key}#{count}");
        }
        above.push(key.clone());
        keys.push(key);
    }
    keys
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lines_are_followed_in_both_directions() {
        // Two lines were added on top, 5 and 6 became one, and 9 is gone.
        let lines = Lines(vec![(1..1, 1..3), (5..7, 7..8), (9..10, 10..10)]);
        for (old, new) in [(1, 3), (4, 6), (7, 8), (8, 9), (10, 10)] {
            assert_eq!(lines.forward(old), Some(new));
            assert_eq!(lines.back(new), Some(old));
        }
        for gone in [5, 6, 9] {
            assert_eq!(lines.forward(gone), None);
        }
        for new in [1, 2, 7] {
            assert_eq!(lines.back(new), None);
        }
    }
}
