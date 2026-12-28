use std::path::{Path, PathBuf};
use std::{fs, io};

use super::Kind;
use super::lexer::{Lexer, Token};

const LARGEST: u64 = 4 * 1024 * 1024;

/// A file that was read and split into tokens.
#[derive(Debug)]
pub struct Source {
    lines: Vec<Line>,
}

#[derive(Debug)]
struct Line {
    text: String,
    tokens: Vec<Token>,
}

impl Source {
    pub fn read(file: &Path) -> io::Result<Self> {
        if fs::metadata(file)?.len() > LARGEST {
            return Err(io::Error::other("this file is too large to show"));
        }
        Ok(Self::new(&String::from_utf8_lossy(&fs::read(file)?)))
    }

    pub fn new(text: &str) -> Self {
        let mut lexer = Lexer::default();
        let lines = text.lines().map(|line| Line {
            text: line.to_owned(),
            tokens: lexer.line(line),
        });
        Self {
            lines: lines.collect(),
        }
    }

    pub fn len(&self) -> usize {
        self.lines.len()
    }

    pub fn text(&self, line: usize) -> &str {
        self.lines.get(line).map_or("", |line| &line.text)
    }

    pub fn tokens(&self, line: usize) -> &[Token] {
        self.lines.get(line).map_or(&[], |line| &line.tokens)
    }

    /// The names of a line that a cursor can stand on.
    pub fn names(&self, line: usize) -> impl DoubleEndedIterator<Item = &Token> {
        let is_name = |token: &&Token| matches!(token.kind, Kind::Name | Kind::Type);
        self.tokens(line).iter().filter(is_name)
    }

    /// Turns a byte into the protocol's column, which counts UTF-16 units from 1.
    pub fn column(&self, line: usize, byte: usize) -> u32 {
        let before = self.text(line).get(..byte).unwrap_or_default();
        u32::try_from(before.encode_utf16().count() + 1).unwrap_or(1)
    }

    /// The byte at a column of the protocol.
    pub fn byte(&self, line: usize, column: u32) -> usize {
        let text = self.text(line);
        let mut left = (column as usize).saturating_sub(1);
        for (byte, letter) in text.char_indices() {
            if left == 0 {
                return byte;
            }
            left = left.saturating_sub(letter.len_utf16());
        }
        text.len()
    }
}

const CODE: [&str; 8] = ["ts", "tsx", "mts", "cts", "js", "jsx", "mjs", "cjs"];

pub fn is_code(file: &Path) -> bool {
    let extension = file.extension().and_then(|extension| extension.to_str());
    extension.is_some_and(|extension| CODE.contains(&extension))
}

/// The text of some lines, for a list of places.
pub fn read_lines(places: &[(PathBuf, u32)]) -> Vec<String> {
    let mut open: Option<(&Path, Vec<String>)> = None;
    let read = |file: &Path| {
        let bytes = fs::read(file).unwrap_or_default();
        let text = String::from_utf8_lossy(&bytes);
        text.lines().map(str::to_owned).collect::<Vec<_>>()
    };
    places
        .iter()
        .map(|(file, line)| {
            let lines = match &open {
                Some((name, lines)) if name == file => lines,
                _ => &open.insert((file, read(file))).1,
            };
            let index = (*line as usize).saturating_sub(1);
            lines
                .get(index)
                .map_or(String::new(), |line| line.trim().to_owned())
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn columns_count_like_the_protocol() {
        let source = Source::new("const ü = '😀' + name;");
        let name = source.names(0).last().unwrap();
        let column = source.column(0, name.range.start);
        assert_eq!(column, 18);
        assert_eq!(source.byte(0, column), name.range.start);
        assert_eq!((source.byte(0, 0), source.byte(5, 3)), (0, 0));
    }
}
