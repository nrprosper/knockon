use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

use knockon_protocol::{Location, SymbolKind};

use crate::Project;

const LONGEST_LINE: usize = 160;

/// Builds an answer that people and agents can read.
pub struct Text<'a> {
    project: &'a Project,
    /// How many rows a list may have.
    limit: usize,
    written: String,
    files: HashMap<PathBuf, Vec<String>>,
}

impl<'a> Text<'a> {
    pub fn new(project: &'a Project, limit: Option<usize>) -> Self {
        Self {
            project,
            limit: limit.unwrap_or(usize::MAX),
            written: String::new(),
            files: HashMap::new(),
        }
    }

    pub fn finish(self) -> String {
        self.written
    }

    /// Source code may hold codes that change the terminal, so they are left out.
    pub fn line(&mut self, text: impl AsRef<str>) {
        let letters = text.as_ref().trim_end().chars();
        let shown = letters.filter(|letter| !letter.is_control() || *letter == '\t');
        self.written.extend(shown);
        self.written.push('\n');
    }

    /// A title after an empty line.
    pub fn title(&mut self, text: impl AsRef<str>) {
        if !self.written.is_empty() {
            self.written.push('\n');
        }
        self.line(text);
    }

    /// One row for each item, and how many were left out.
    pub fn list<T>(&mut self, items: &[T], mut write: impl FnMut(&mut Self, &T)) {
        for item in items.iter().take(self.limit) {
            write(self, item);
        }
        self.left_out(items.len(), "");
    }

    fn left_out(&mut self, count: usize, what: &str) {
        if let Some(rest @ 1..) = count.checked_sub(self.limit) {
            self.line(format!("  … and {rest} more{what}"));
        }
    }

    pub fn file(&self, file: &Path) -> String {
        self.project.shorten(file).display().to_string()
    }

    pub fn place(&self, location: &Location) -> String {
        format!("{}:{}", self.file(&location.file), location.line)
    }

    /// Places grouped by file, each with its line of code.
    pub fn places(&mut self, places: &[Location]) {
        let mut last = None;
        for place in places.iter().take(self.limit) {
            if last != Some(&place.file) {
                let file = self.file(&place.file);
                self.title(file);
                last = Some(&place.file);
            }
            let code = self.code(place);
            self.line(format!("  {}: {code}", place.line));
        }
        let mut files: Vec<_> = places.iter().skip(self.limit).map(|at| &at.file).collect();
        files.dedup();
        let what = format!(" in {}", count(files.len(), "file"));
        self.left_out(places.len(), &what);
    }

    pub fn code(&mut self, place: &Location) -> String {
        let lines = self.files.entry(place.file.clone()).or_insert_with(|| {
            let text = fs::read_to_string(&place.file).unwrap_or_default();
            text.lines().map(str::to_owned).collect()
        });
        let line = (place.line as usize)
            .checked_sub(1)
            .and_then(|index| lines.get(index));
        let line = line.map_or("", |line| line.trim());
        match line.char_indices().nth(LONGEST_LINE) {
            Some((end, _)) => format!("{}…", &line[..end]),
            None => line.to_owned(),
        }
    }
}

pub fn count(count: usize, what: &str) -> String {
    let plural = if count == 1 { "" } else { "s" };
    format!("{count} {what}{plural}")
}

pub fn kind(kind: SymbolKind) -> &'static str {
    match kind {
        SymbolKind::Class => "class",
        SymbolKind::Interface => "interface",
        SymbolKind::Type => "type",
        SymbolKind::Enum => "enum",
        SymbolKind::Function => "function",
        SymbolKind::Method => "method",
        SymbolKind::Property => "property",
        SymbolKind::Variable => "variable",
        SymbolKind::Module => "module",
        SymbolKind::Other => "symbol",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn project() -> Project {
        Project {
            root: "/shop".into(),
            base: "/shop".into(),
        }
    }

    #[test]
    fn long_lists_say_what_is_missing() {
        let project = project();
        let places: Vec<_> = (1..=5)
            .map(|line| Location {
                file: format!("/shop/{}.ts", line / 4).into(),
                line,
                column: 1,
            })
            .collect();
        let mut text = Text::new(&project, Some(2));
        text.places(&places);
        assert_eq!(
            text.finish(),
            "0.ts\n  1:\n  2:\n  … and 3 more in 2 files\n"
        );
        let mut text = Text::new(&project, Some(4));
        text.list(&places, |text, place| text.line(place.line.to_string()));
        assert_eq!(text.finish(), "1\n2\n3\n4\n  … and 1 more\n");
        let mut text = Text::new(&project, Some(5));
        text.list(&places, |text, place| text.line(place.line.to_string()));
        assert_eq!(text.finish(), "1\n2\n3\n4\n5\n");
    }

    #[test]
    fn code_cannot_change_the_terminal() {
        let project = project();
        let mut text = Text::new(&project, None);
        text.line("a\x1b[31m\u{9b}b\tc\r");
        assert_eq!(text.finish(), "a[31mb\tc\n");
    }
}
