//! Finds the places in the code that a program's output names.

use std::ops::Range;
use std::path::{Path, PathBuf};

/// A row of a terminal. Long lines go on in the next row.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Printed {
    pub text: String,
    pub goes_on: bool,
}

/// Such as `src/users.ts:12:5`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Place {
    pub file: PathBuf,
    pub line: u32,
    pub column: u32,
    /// The row where it starts, and its letters counted from the start of that row.
    pub row: usize,
    pub letters: Range<usize>,
}

/// Places in files of the project. Paths can start at any of the folders.
pub fn find_places(rows: &[Printed], folders: &[&Path]) -> Vec<Place> {
    let mut places = Vec::new();
    let mut row = 0;
    while row < rows.len() {
        let rest = &rows[row..];
        let count = 1 + rest.iter().take_while(|row| row.goes_on).count();
        let line: String = rest.iter().take(count).map(|row| &*row.text).collect();
        for (letters, name, line, column) in candidates(&line) {
            let Some(file) = resolve(name, folders) else {
                continue;
            };
            let (row, letters) = locate(rest, row, letters);
            places.push(Place {
                file,
                line,
                column,
                row,
                letters,
            });
        }
        row += count;
    }
    places
}

fn locate(rows: &[Printed], first: usize, letters: Range<usize>) -> (usize, Range<usize>) {
    let mut start = letters.start;
    for (index, row) in rows.iter().enumerate() {
        let length = row.text.chars().count();
        if start < length {
            return (first + index, start..start + letters.len());
        }
        start -= length;
    }
    (first, letters)
}

// Code that isn't the user's own is rarely what they look for.
fn resolve(name: &str, folders: &[&Path]) -> Option<PathBuf> {
    let name = name.strip_prefix("file://").unwrap_or(name);
    if name.contains("node_modules/") {
        return None;
    }
    let mut files = folders.iter().map(|folder| folder.join(name));
    files.find(|file| file.is_file() && folders.iter().any(|folder| file.starts_with(folder)))
}

type Candidate<'a> = (Range<usize>, &'a str, u32, u32);

fn candidates(line: &str) -> Vec<Candidate<'_>> {
    let is_around = |letter: char| letter.is_whitespace() || "'\"`<>[]{}|│❯".contains(letter);
    let mut found = Vec::new();
    let mut at = 0;
    for word in line.split(is_around) {
        let start = at;
        // The letter that was split at is gone from the word.
        let end = start + word.len();
        at = end + line[end..].chars().next().map_or(0, char::len_utf8);
        let opening = word.len() - word.trim_start_matches('(').len();
        let word = &word[opening..];
        if let Some((length, name, row, column)) = parse(word) {
            let before = line[..start + opening].chars().count();
            let letters = before..before + word[..length].chars().count();
            found.push((letters, name, row, column));
        }
    }
    found
}

/// Reads `name:12:5`, `name:12` and `name(12,5)`, with how much of the text belongs to it.
fn parse(word: &str) -> Option<(usize, &str, u32, u32)> {
    if let Some((name, rest)) = word.split_once('(')
        && let Some((numbers, _)) = rest.split_once(')')
        && let Some((line, column)) = numbers.split_once(',')
        && let (Ok(line), Ok(column)) = (line.parse(), column.parse())
    {
        let length = name.len() + numbers.len() + 2;
        return is_file_name(name).then_some((length, name, line, column));
    }
    // A name can hold colons too, as in `file:///app/users.ts:3`.
    for (index, _) in word.match_indices(':') {
        let name = &word[..index];
        let Some((line, after)) = number(&word[index + 1..]) else {
            continue;
        };
        if !is_file_name(name) {
            continue;
        }
        let mut length = word.len() - after.len();
        let mut column = 1;
        if let Some((value, after)) = after.strip_prefix(':').and_then(number) {
            column = value;
            length = word.len() - after.len();
        }
        return Some((length, name, line, column));
    }
    None
}

fn number(text: &str) -> Option<(u32, &str)> {
    let is_digit = |letter: char| letter.is_ascii_digit();
    let end = text.find(|letter| !is_digit(letter)).unwrap_or(text.len());
    Some((text[..end].parse().ok()?, &text[end..]))
}

fn is_file_name(name: &str) -> bool {
    Path::new(name).extension().is_some()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(line: &str) -> Vec<(&str, u32, u32)> {
        let found = candidates(line).into_iter();
        let found = found.map(|(letters, name, line_number, column)| {
            let shown: String = line
                .chars()
                .skip(letters.start)
                .take(letters.len())
                .collect();
            assert!(shown.starts_with(name), "{shown} in {line}");
            (name, line_number, column)
        });
        found.collect()
    }

    #[test]
    fn reads_the_ways_that_tools_name_a_place() {
        for (line, wanted) in [
            (
                "    at Users.find (src/users.ts:12:5)",
                ("src/users.ts", 12, 5),
            ),
            (" ❯ src/users.spec.ts:7:19", ("src/users.spec.ts", 7, 19)),
            (
                "src/users.ts(3,14): error TS2322: No",
                ("src/users.ts", 3, 14),
            ),
            ("\"src/a.ts:4\": failed", ("src/a.ts", 4, 1)),
            ("at file:///app/a.mjs:9:2", ("file:///app/a.mjs", 9, 2)),
            ("é /app/b.ts:10:1 - error", ("/app/b.ts", 10, 1)),
        ] {
            assert_eq!(read(line), [wanted], "{line}");
        }
        for line in [
            "at 12:30:05",
            "http://localhost:3000",
            "Tests: 3 passed",
            "a.ts:",
        ] {
            assert_eq!(read(line), [], "{line}");
        }
    }

    #[test]
    fn a_place_can_go_on_in_the_next_row() {
        let folder = Path::new(env!("CARGO_MANIFEST_DIR"));
        let printed = |text: &str, goes_on| Printed {
            text: text.to_owned(),
            goes_on,
        };
        let rows = [
            printed("ok", false),
            printed("  at run (sr", true),
            printed("c/lib.rs:3:1)", false),
            printed("src/missing.rs:1:1", false),
        ];
        let places = find_places(&rows, &[folder]);
        assert_eq!(places.len(), 1);
        assert_eq!(places[0].file, folder.join("src/lib.rs"));
        assert_eq!((places[0].row, places[0].letters.clone()), (1, 10..24));
    }
}
