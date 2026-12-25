use std::ops::Range;

/// A file's text. The engine counts in UTF-16 units, and everything here counts in bytes.
#[derive(Debug)]
pub struct Text {
    content: String,
    lines: Vec<Start>,
}

#[derive(Clone, Copy, Debug)]
struct Start {
    byte: usize,
    unit: usize,
}

impl Text {
    pub fn new(content: String) -> Self {
        let mut start = Start { byte: 0, unit: 0 };
        let mut lines = vec![start];
        for line in content.split_inclusive('\n') {
            start.byte += line.len();
            start.unit += line.encode_utf16().count();
            if line.ends_with('\n') {
                lines.push(start);
            }
        }
        Self { content, lines }
    }

    pub fn content(&self) -> &str {
        &self.content
    }

    pub fn slice(&self, range: Range<usize>) -> &str {
        self.content.get(range).unwrap_or_default()
    }

    /// The byte at a line and column, both from 1.
    pub fn at(&self, line: u32, column: u32) -> Option<usize> {
        let start = self.lines.get(line.checked_sub(1)? as usize)?;
        self.byte(start.unit + column.checked_sub(1)? as usize)
    }

    /// The byte at an offset in UTF-16 units.
    pub fn byte(&self, unit: usize) -> Option<usize> {
        let line = self.lines.partition_point(|start| start.unit <= unit) - 1;
        let start = self.lines[line];
        let (mut byte, mut at) = (start.byte, start.unit);
        let mut letters = self.content[start.byte..].chars();
        while at < unit {
            let letter = letters.next()?;
            byte += letter.len_utf8();
            at += letter.len_utf16();
        }
        (at == unit).then_some(byte)
    }

    /// The line and column of a byte, both from 1.
    pub fn place(&self, byte: usize) -> (u32, u32) {
        let line = self.line(byte);
        let start = self.lines[line - 1].byte;
        let column = self.slice(start..byte).encode_utf16().count() + 1;
        (number(line), number(column))
    }

    /// The line that a byte is on, from 1.
    pub fn line(&self, byte: usize) -> usize {
        self.lines.partition_point(|start| start.byte <= byte)
    }

    /// The blanks that a line starts with.
    pub fn indent(&self, line: usize) -> &str {
        let text = &self.content[self.lines[line - 1].byte..];
        let end = text.find(|letter: char| letter != ' ' && letter != '\t');
        &text[..end.unwrap_or(text.len())]
    }
}

pub fn number(value: usize) -> u32 {
    u32::try_from(value).unwrap_or(u32::MAX)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn units_and_bytes_differ_after_other_letters() {
        let text = Text::new("a😀b\n  é = c;\n".to_owned());
        assert_eq!(text.at(1, 4), Some(5));
        assert_eq!(text.slice(5..6), "b");
        assert_eq!(text.at(2, 7), text.content().find('c'));
        assert_eq!(text.place(text.content().find('c').unwrap()), (2, 7));
        // Half of a letter is no place.
        assert_eq!(text.at(1, 3), None);
        assert_eq!(text.indent(2), "  ");
        assert_eq!((text.at(4, 1), text.at(3, 1)), (None, Some(14 + 3)));
    }
}
