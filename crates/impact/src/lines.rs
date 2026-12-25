use knockon_git::Replaced;

/// Where a line of the old version is now, or nothing when it was replaced.
pub fn forward(replaced: &[Replaced], line: u32) -> Option<u32> {
    let mut moved = line;
    for Replaced { old, new } in replaced {
        if old.contains(&line) {
            return None;
        }
        if old.end > line {
            break;
        }
        moved = moved + (new.end - new.start) - (old.end - old.start);
    }
    Some(moved)
}

/// The closest place in the new version for a line that may be gone.
pub fn nearest(replaced: &[Replaced], line: u32) -> u32 {
    forward(replaced, line).unwrap_or_else(|| {
        let around = replaced.iter().find(|found| found.old.contains(&line));
        around.map_or(line, |found| found.new.start.max(1))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lines_move_with_the_edits_above_them() {
        // Two lines were added on top, 5 and 6 became one, and 9 is gone.
        let replaced = [
            Replaced {
                old: 1..1,
                new: 1..3,
            },
            Replaced {
                old: 5..7,
                new: 7..8,
            },
            Replaced {
                old: 9..10,
                new: 10..10,
            },
        ];
        let moved: Vec<_> = (1..=10).map(|line| forward(&replaced, line)).collect();
        let (gone, at) = (None, Some);
        assert_eq!(
            moved,
            [
                at(3),
                at(4),
                at(5),
                at(6),
                gone,
                gone,
                at(8),
                at(9),
                gone,
                at(10)
            ]
        );
        assert_eq!((nearest(&replaced, 6), nearest(&replaced, 9)), (7, 10));
    }
}
