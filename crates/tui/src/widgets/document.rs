use std::path::Path;

use knockon_git::{CommitDetail, Diff, LineKind};
use ratatui::style::Style;
use ratatui::text::{Line, Span};

use super::row;
use crate::text::{self, printable};
use crate::theme::Theme;

/// A diff arranged for reading: Git's technical header lines are left out.
#[derive(Clone, Debug)]
pub struct Document {
    pub diff: Diff,
    rows: Vec<Row>,
    counts: Vec<Count>,
    digits: usize,
}

/// How many lines a file gained and lost.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Count {
    pub added: usize,
    pub removed: usize,
}

#[derive(Clone, Debug)]
enum Row {
    Title(String),
    Text(String),
    File(usize),
    Line(usize),
}

impl Document {
    pub fn of_diff(diff: Diff) -> Self {
        let mut rows = Vec::with_capacity(diff.lines.len());
        add_diff(&diff, &mut rows);
        // The pane's title already names the only file.
        if diff.files.len() == 1 {
            rows.retain(|row| !matches!(row, Row::File(_)));
        }
        Self::new(diff, rows)
    }

    pub fn of_commit(detail: CommitDetail, now: i64) -> Self {
        let commit = &detail.commit;
        let mut message = detail.message.lines();
        let subject = message.next().unwrap_or_default();
        let age = match text::age(commit.time, now).as_str() {
            "now" => "just now".to_owned(),
            age => format!("{age} ago"),
        };
        let author = printable(commit.author.as_bytes());
        let mut rows = vec![
            Row::Title(printable(subject.as_bytes())),
            Row::Text(format!("{author}, {age}")),
        ];
        rows.extend(message.map(|line| Row::Text(printable(line.as_bytes()))));
        rows.push(Row::Text(String::new()));
        add_diff(&detail.diff, &mut rows);
        Self::new(detail.diff, rows)
    }

    fn new(diff: Diff, mut rows: Vec<Row>) -> Self {
        if diff.is_cut {
            let note = "The rest is too large to show. Open the file to see it.";
            rows.push(Row::Text(note.to_owned()));
        }
        let numbers = diff.lines.iter().filter_map(|line| line.new.max(line.old));
        let digits = numbers.max().unwrap_or(0).to_string().len();
        let counts = count(&diff);
        Self {
            diff,
            rows,
            counts,
            digits,
        }
    }

    pub fn len(&self) -> usize {
        self.rows.len()
    }

    pub fn hunk_at(&self, row: usize) -> Option<usize> {
        let Row::Line(line) = self.rows.get(row)? else {
            return None;
        };
        let hunk = self.diff.hunk_at(*line)?;
        self.diff.hunks[hunk].lines.contains(line).then_some(hunk)
    }

    pub fn next_hunk(&self, row: usize) -> Option<usize> {
        (row + 1..self.rows.len()).find(|row| self.is_hunk_start(*row))
    }

    pub fn previous_hunk(&self, row: usize) -> Option<usize> {
        (0..row.min(self.rows.len()))
            .rev()
            .find(|row| self.is_hunk_start(*row))
    }

    /// The file and line to open in an editor for a row.
    pub fn place(&self, row: usize) -> Option<(&Path, u32)> {
        let found = match self.rows.get(row)? {
            Row::Title(_) | Row::Text(_) => return None,
            Row::File(file) => (self.diff.files.get(*file)?, 1),
            Row::Line(line) => {
                let number = self
                    .diff
                    .new_line_near(self.changed_line(*line))
                    .unwrap_or(1);
                (self.diff.file_at(*line)?, number.max(1))
            }
        };
        Some((&found.0.path, found.1))
    }

    pub fn total(&self) -> Count {
        self.counts
            .iter()
            .fold(Count::default(), |sum, count| Count {
                added: sum.added + count.added,
                removed: sum.removed + count.removed,
            })
    }

    /// `shift` hides letters at the start of long lines, and `width` is what fits.
    pub fn draw_row(&self, index: usize, shift: usize, width: u16, theme: &Theme) -> Line<'static> {
        let line = match &self.rows[index] {
            Row::Title(text) => return Line::styled(shifted(text, shift), theme.strong),
            Row::Text(text) => return Line::styled(shifted(text, shift), theme.muted),
            Row::File(file) => return self.draw_file(*file, width, theme),
            Row::Line(line) => &self.diff.lines[*line],
        };
        // A minified file can hold megabytes on one line, and only the start is visible.
        let bytes = self.diff.text_of(line);
        let visible = &bytes[..bytes.len().min((shift + usize::from(width)) * 4)];
        let (mark, content) = match line.kind {
            LineKind::Hunk => ("…", hunk_context(visible)),
            LineKind::Header | LineKind::Note => (" ", visible),
            LineKind::Added => ("+", visible.get(1..).unwrap_or_default()),
            LineKind::Removed => ("-", visible.get(1..).unwrap_or_default()),
            LineKind::Context => (" ", visible.get(1..).unwrap_or_default()),
        };
        let (row_style, mark_style, text_style) = match line.kind {
            LineKind::Added => (theme.added_line, theme.good, Style::new()),
            LineKind::Removed => (theme.removed_line, theme.bad, Style::new()),
            LineKind::Context => (Style::new(), Style::new(), Style::new()),
            LineKind::Hunk | LineKind::Header | LineKind::Note => {
                (Style::new(), theme.faint, theme.muted)
            }
        };
        let digits = self.digits;
        let number =
            |number: Option<u32>| number.map_or(String::new(), |number| number.to_string());
        let (old, new) = (number(line.old), number(line.new));
        Line::from(vec![
            Span::styled(format!("{old:>digits$} {new:>digits$} "), theme.faint),
            Span::styled(format!("{mark} "), mark_style),
            Span::styled(shifted(&printable(content), shift), text_style),
        ])
        .style(row_style)
    }

    fn draw_file(&self, file: usize, width: u16, theme: &Theme) -> Line<'static> {
        let path = self.diff.files[file].path.as_os_str();
        let name = Span::styled(printable(path.as_encoded_bytes()), theme.strong);
        row(vec![name], self.counts[file].spans(theme), width).style(theme.bar)
    }

    // A hunk's own title stands for its first change.
    fn changed_line(&self, line: usize) -> usize {
        if self.diff.lines[line].kind != LineKind::Hunk {
            return line;
        }
        let is_change = |line: &usize| {
            let kind = self.diff.lines[*line].kind;
            matches!(kind, LineKind::Added | LineKind::Removed)
        };
        let hunk = self.diff.hunk_at(line).map(|hunk| &self.diff.hunks[hunk]);
        hunk.and_then(|hunk| hunk.lines.clone().find(is_change))
            .unwrap_or(line)
    }

    /// True for one file's changes, and false for a commit with its message.
    pub fn is_plain_diff(&self) -> bool {
        !matches!(self.rows.first(), Some(Row::Title(_)))
    }

    /// The first line that was added or removed.
    pub fn first_change(&self) -> Option<usize> {
        self.rows.iter().position(|row| {
            let Row::Line(line) = row else { return false };
            let kind = self.diff.lines[*line].kind;
            matches!(kind, LineKind::Added | LineKind::Removed)
        })
    }

    fn is_hunk_start(&self, row: usize) -> bool {
        let hunk = self.hunk_at(row);
        hunk.is_some() && (row == 0 || self.hunk_at(row - 1) != hunk)
    }
}

impl Count {
    pub fn spans(self, theme: &Theme) -> Vec<Span<'static>> {
        [
            (self.added, "+", theme.good),
            (self.removed, "-", theme.bad),
        ]
        .into_iter()
        .filter(|(count, ..)| *count > 0)
        .map(|(count, sign, style)| Span::styled(format!(" {sign}{count}"), style))
        .collect()
    }
}

fn count(diff: &Diff) -> Vec<Count> {
    let mut counts = vec![Count::default(); diff.files.len()];
    for hunk in &diff.hunks {
        let count = &mut counts[hunk.file];
        for line in &diff.lines[hunk.lines.clone()] {
            match line.kind {
                LineKind::Added => count.added += 1,
                LineKind::Removed => count.removed += 1,
                _ => {}
            }
        }
    }
    counts
}

// `@@ -1,3 +1,4 @@ class Users` says which function or class the lines are in.
fn hunk_context(header: &[u8]) -> &[u8] {
    let marks = header.iter().take_while(|byte| **byte == b'@').count();
    let end = header
        .windows(marks.max(1))
        .skip(marks)
        .position(|window| window.iter().all(|byte| *byte == b'@'));
    end.and_then(|end| header.get(end + marks * 2 + 1..))
        .unwrap_or_default()
}

fn add_diff(diff: &Diff, rows: &mut Vec<Row>) {
    let mut files = diff.files.iter().enumerate().peekable();
    for (index, line) in diff.lines.iter().enumerate() {
        if let Some((file, _)) = files.next_if(|(_, file)| file.start == index) {
            if !rows.is_empty() && file > 0 {
                rows.push(Row::Text(String::new()));
            }
            rows.push(Row::File(file));
        }
        let text = diff.text_of(line);
        let is_shown = match line.kind {
            LineKind::Header => is_worth_reading(text),
            // Above the first line of a file there is nothing that was left out.
            LineKind::Hunk => !starts_at_the_top(text),
            _ => true,
        };
        if is_shown {
            rows.push(Row::Line(index));
        }
    }
}

// Renames, permissions and binary files have no hunks that would explain them.
fn is_worth_reading(header: &[u8]) -> bool {
    let known = ["old mode", "new mode", "rename ", "copy ", "Binary "];
    known
        .iter()
        .any(|prefix| header.starts_with(prefix.as_bytes()))
}

fn starts_at_the_top(hunk: &[u8]) -> bool {
    let mut words = hunk.split(|byte| *byte == b' ').skip(1);
    words.next().is_some_and(|old| {
        let line = old.split(|byte| *byte == b',').next();
        matches!(line, Some(b"-0" | b"-1"))
    })
}

fn shifted(text: &str, shift: usize) -> String {
    text.chars().skip(shift).collect()
}
