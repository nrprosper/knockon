use std::ops::Range;
use std::path::PathBuf;

use crate::GitError;
use crate::repository::path;

/// A parsed patch. It keeps Git's exact bytes, so a hunk can be applied unchanged.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Diff {
    text: Vec<u8>,
    pub files: Vec<FilePatch>,
    pub hunks: Vec<Hunk>,
    pub lines: Vec<Line>,
    /// True when the patch was too large to read whole.
    pub is_cut: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FilePatch {
    pub path: PathBuf,
    /// Index of the file's first line in `Diff::lines`.
    pub start: usize,
    header: Range<usize>,
}

/// The line indexes of one hunk, starting with its `@@` line.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hunk {
    pub file: usize,
    pub lines: Range<usize>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LineKind {
    Header,
    Hunk,
    Context,
    Added,
    Removed,
    Note,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Line {
    pub kind: LineKind,
    pub old: Option<u32>,
    pub new: Option<u32>,
    bytes: Range<usize>,
}

impl Diff {
    /// Reads a patch that didn't come from Git itself.
    pub fn read(text: String) -> Self {
        Self::parse(text.into_bytes(), false)
    }

    pub(crate) fn parse(text: Vec<u8>, is_cut: bool) -> Self {
        let mut parser = Parser::default();
        let mut start = 0;
        for line in text.split_inclusive(|byte| *byte == b'\n') {
            parser.read(line, start);
            start += line.len();
        }
        Self {
            text,
            is_cut,
            ..parser.finish()
        }
    }

    /// The line without its line break.
    pub fn text_of(&self, line: &Line) -> &[u8] {
        let bytes = &self.text[line.bytes.clone()];
        bytes.strip_suffix(b"\n").unwrap_or(bytes)
    }

    pub fn is_empty(&self) -> bool {
        self.lines.is_empty()
    }

    pub fn hunk_at(&self, line: usize) -> Option<usize> {
        let after = self.hunks.partition_point(|hunk| hunk.lines.start <= line);
        after.checked_sub(1)
    }

    pub fn file_at(&self, line: usize) -> Option<&FilePatch> {
        let after = self.files.partition_point(|file| file.start <= line);
        self.files.get(after.checked_sub(1)?)
    }

    /// The line number in the new file that is closest to a line of the patch.
    pub fn new_line_near(&self, line: usize) -> Option<u32> {
        let hunk = self.hunks.get(self.hunk_at(line)?)?;
        let from = line.clamp(hunk.lines.start, hunk.lines.end.saturating_sub(1));
        let numbers = |range: Range<usize>| self.lines[range].iter().filter_map(|line| line.new);
        numbers(from..hunk.lines.end)
            .next()
            .or_else(|| numbers(hunk.lines.clone()).next_back())
    }

    pub(crate) fn single_hunk(&self, hunk: usize) -> Result<Vec<u8>, GitError> {
        let hunk = self.hunks.get(hunk).ok_or(GitError::Unreadable("hunk"))?;
        let header = &self.text[self.files[hunk.file].header.clone()];
        let is_rename = header
            .split(|byte| *byte == b'\n')
            .any(|line| line.starts_with(b"rename from ") || line.starts_with(b"copy from "));
        let refusal = if is_rename {
            Some("This file was renamed, so take the whole file")
        } else if self.is_cut {
            Some("This diff is too large to take apart, so take the whole file")
        } else if header.starts_with(b"diff --cc ") {
            Some("Resolve the conflict, then stage the whole file")
        } else {
            None
        };
        if let Some(refusal) = refusal {
            return Err(GitError::Refused(refusal.to_owned()));
        }
        let lines = &self.lines[hunk.lines.clone()];
        let body = lines[0].bytes.start..lines[lines.len() - 1].bytes.end;
        Ok([header, &self.text[body]].concat())
    }
}

#[derive(Default)]
struct Parser {
    diff: Diff,
    old: u32,
    new: u32,
    old_left: u32,
    new_left: u32,
    /// How many files the hunk compares with. Conflicts have two.
    parents: usize,
}

impl Parser {
    fn read(&mut self, line: &[u8], start: usize) {
        let bytes = start..start + line.len();
        let content = line.strip_suffix(b"\n").unwrap_or(line);
        if line.starts_with(b"\\") {
            return self.push(LineKind::Note, bytes, false, false);
        }
        if self.parents == 1 && (self.old_left > 0 || self.new_left > 0) {
            return self.read_change(content, bytes);
        }
        if self.parents > 1 && matches!(line.first(), Some(b' ' | b'+' | b'-')) {
            return self.read_conflict(line, bytes);
        }
        if line.starts_with(b"diff --") {
            self.parents = 0;
            self.diff.files.push(FilePatch {
                path: path_in_title(content),
                start: self.diff.lines.len(),
                header: bytes.clone(),
            });
        } else if line.starts_with(b"@@") {
            return self.open_hunk(content, bytes);
        }
        if let Some(file) = self.diff.files.last_mut() {
            file.header.end = bytes.end;
            for prefix in [&b"--- a/"[..], b"+++ b/", b"rename to "] {
                if let Some(found) = path_after(content, prefix) {
                    file.path = found;
                }
            }
        }
        self.push(LineKind::Header, bytes, false, false);
    }

    fn open_hunk(&mut self, line: &[u8], bytes: Range<usize>) {
        self.parents = line.iter().take_while(|byte| **byte == b'@').count() - 1;
        let header = String::from_utf8_lossy(line);
        let mut ranges = header.split(' ').skip(1);
        (self.old, self.old_left) = range(ranges.next(), '-');
        (self.new, self.new_left) = range(ranges.nth(self.parents - 1), '+');
        self.diff.hunks.push(Hunk {
            file: self.diff.files.len().saturating_sub(1),
            lines: self.diff.lines.len()..self.diff.lines.len(),
        });
        self.push(LineKind::Hunk, bytes, false, false);
    }

    fn read_change(&mut self, line: &[u8], bytes: Range<usize>) {
        let (kind, in_old, in_new) = match line.first() {
            Some(b'+') => (LineKind::Added, false, true),
            Some(b'-') => (LineKind::Removed, true, false),
            _ => (LineKind::Context, true, true),
        };
        self.old_left = self.old_left.saturating_sub(u32::from(in_old));
        self.new_left = self.new_left.saturating_sub(u32::from(in_new));
        self.push(kind, bytes, in_old, in_new);
    }

    fn read_conflict(&mut self, line: &[u8], bytes: Range<usize>) {
        let marks = &line[..self.parents.min(line.len())];
        if marks.contains(&b'-') {
            self.push(LineKind::Removed, bytes, false, false);
        } else if marks.contains(&b'+') {
            self.push(LineKind::Added, bytes, false, true);
        } else {
            self.push(LineKind::Context, bytes, false, true);
        }
    }

    fn push(&mut self, kind: LineKind, bytes: Range<usize>, in_old: bool, in_new: bool) {
        self.diff.lines.push(Line {
            kind,
            old: in_old.then_some(self.old),
            new: in_new.then_some(self.new),
            bytes,
        });
        self.old += u32::from(in_old);
        self.new += u32::from(in_new);
        if kind != LineKind::Header
            && let Some(hunk) = self.diff.hunks.last_mut()
        {
            hunk.lines.end = self.diff.lines.len();
        }
    }

    fn finish(self) -> Diff {
        self.diff
    }
}

// Reads `-12,3`. A missing count means one line.
fn range(part: Option<&str>, sign: char) -> (u32, u32) {
    let part = part.unwrap_or_default().trim_start_matches(sign);
    let (start, count) = part.split_once(',').unwrap_or((part, "1"));
    (start.parse().unwrap_or(0), count.parse().unwrap_or(0))
}

// Only used for files without content changes, where both names are the same.
fn path_in_title(line: &[u8]) -> PathBuf {
    if let Some(name) = line.strip_prefix(b"diff --cc ") {
        return path(&unquoted(name));
    }
    let names = line.strip_prefix(b"diff --git ").unwrap_or(line);
    let second = names.get(names.len() / 2 + 1..).unwrap_or_default();
    let second = unquoted(second);
    path(second.strip_prefix(b"b/").unwrap_or(&second))
}

fn path_after(line: &[u8], prefix: &[u8]) -> Option<PathBuf> {
    if let Some(rest) = line.strip_prefix(prefix) {
        return Some(path(rest.strip_suffix(b"\t").unwrap_or(rest)));
    }
    // Names with special characters are quoted together with their `a/` or `b/`.
    let space = prefix.iter().rposition(|byte| *byte == b' ')? + 1;
    let quoted = line.strip_prefix(&prefix[..space])?;
    if !quoted.starts_with(b"\"") {
        return None;
    }
    Some(path(unquoted(quoted).strip_prefix(&prefix[space..])?))
}

fn unquoted(name: &[u8]) -> Vec<u8> {
    let Some(inner) = name
        .strip_prefix(b"\"")
        .and_then(|name| name.strip_suffix(b"\""))
    else {
        return name.to_vec();
    };
    let mut plain = Vec::with_capacity(inner.len());
    let mut bytes = inner.iter().copied().peekable();
    while let Some(byte) = bytes.next() {
        if byte != b'\\' {
            plain.push(byte);
            continue;
        }
        match bytes.next() {
            Some(b'n') => plain.push(b'\n'),
            Some(b't') => plain.push(b'\t'),
            Some(b'r') => plain.push(b'\r'),
            Some(b'a') => plain.push(7),
            Some(b'b') => plain.push(8),
            Some(b'v') => plain.push(11),
            Some(b'f') => plain.push(12),
            Some(digit @ b'0'..=b'7') => {
                let mut value = u32::from(digit - b'0');
                for _ in 0..2 {
                    if let Some(digit) = bytes.next_if(|byte| (b'0'..=b'7').contains(byte)) {
                        value = value * 8 + u32::from(digit - b'0');
                    }
                }
                plain.push(u8::try_from(value).unwrap_or(b'?'));
            }
            Some(other) => plain.push(other),
            None => {}
        }
    }
    plain
}
