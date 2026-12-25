use std::path::Path;

use knockon_protocol::{Location, Query};
use ratatui::Frame;
use ratatui::crossterm::event::{KeyCode, KeyEvent};
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::text::{Line, Span};

use super::{Focus, halves};
use crate::code::Source;
use crate::effect::Effect;
use crate::questions::Topic;
use crate::text::{count, follow, printable, short_path};
use crate::theme::Theme;
use crate::widgets::{List, ListLook, Step, Viewer, fill, note, padded, row};
use crate::work::Look;

/// A list of places in the code, such as everything that uses a method.
#[derive(Debug)]
pub struct PlacesPage {
    title: String,
    query: Query,
    declarations: Vec<Location>,
    places: Vec<Location>,
    /// The text of each place, once it is read.
    lines: Vec<String>,
    rows: Vec<Row>,
    list: List,
    preview: Viewer,
    total: usize,
    is_complete: bool,
    /// A refresh collects the new answer here, so the old one stays on screen meanwhile.
    incoming: Vec<Location>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Row {
    File(usize),
    Place(usize),
}

impl PlacesPage {
    pub fn new(title: String, query: Query) -> Self {
        Self {
            title,
            query,
            declarations: Vec::new(),
            places: Vec::new(),
            lines: Vec::new(),
            rows: Vec::new(),
            list: List::default(),
            preview: Viewer::default(),
            total: 0,
            is_complete: false,
            incoming: Vec::new(),
        }
    }

    pub fn refresh(&mut self) -> Vec<Effect> {
        self.incoming.clear();
        let mut effects = vec![Effect::Ask(Topic::Places, self.query.clone())];
        if let Query::Usages { file, line, column } = self.query.clone() {
            let query = Query::Definition { file, line, column };
            effects.push(Effect::Ask(Topic::Declaration, query));
        }
        effects.extend(self.preview.reload());
        effects
    }

    /// Returns `None` when the page should close.
    pub fn press(&mut self, key: &KeyEvent) -> Option<Vec<Effect>> {
        let place = self.selected().cloned();
        match (key.code, place) {
            (KeyCode::Esc, _) => return None,
            (KeyCode::Enter, Some(place)) => return Some(vec![Effect::Open(place)]),
            (KeyCode::Char('e'), Some(Location { file, line, .. })) => {
                return Some(vec![Effect::Edit { file, line }]);
            }
            _ => {}
        }
        let Some(step) = Step::from_key(key) else {
            return Some(Vec::new());
        };
        let before = self.list.selected;
        self.list.step(step, self.rows.len());
        self.leave_heading(self.list.selected < before);
        Some(self.look())
    }

    /// Goes along with a file or folder that was moved.
    pub fn follow(&mut self, from: &Path, to: &Path) {
        if let Query::Usages { file, .. }
        | Query::Definition { file, .. }
        | Query::Implementations { file, .. } = &mut self.query
        {
            follow(file, from, to);
        }
        for place in &mut self.places {
            follow(&mut place.file, from, to);
        }
        self.preview.follow(from, to);
    }

    pub fn restart(&mut self) {
        self.incoming.clear();
    }

    pub fn add(&mut self, places: Vec<Location>, total: u32, is_last: bool) -> Vec<Effect> {
        self.incoming.extend(places);
        let is_first_answer = !self.is_complete;
        if !is_last && !is_first_answer {
            return Vec::new();
        }
        let selected = self.selected().cloned();
        if is_last {
            self.places = std::mem::take(&mut self.incoming);
        } else {
            self.places.clone_from(&self.incoming);
        }
        self.total = total as usize;
        self.is_complete = is_last;
        self.arrange();
        let same = selected.and_then(|place| {
            let is_same = |row: &Row| matches!(row, Row::Place(at) if self.places[*at] == place);
            self.rows.iter().position(is_same)
        });
        self.list.selected = same.unwrap_or(self.list.selected);
        self.list.clamp(self.rows.len());
        self.leave_heading(false);
        let mut effects = self.look();
        if is_last {
            let places = self.places.iter();
            let lines = places.map(|place| (place.file.clone(), place.line));
            effects.push(Effect::Look(Look::Lines(lines.collect())));
        }
        effects
    }

    pub fn show_declarations(&mut self, declarations: Vec<Location>) {
        self.declarations = declarations;
    }

    fn is_declaration(&self, place: &Location) -> bool {
        let is_same = |other: &Location| other.file == place.file && other.line == place.line;
        self.declarations.iter().any(is_same)
    }

    /// Says how much there is, without counting the declaration as a usage.
    fn summary(&self) -> String {
        if !self.is_complete {
            return match self.places.len() {
                0 => "looking".to_owned(),
                places => format!("{places} of {}", self.total),
            };
        }
        let used = self
            .places
            .iter()
            .filter(|place| !self.is_declaration(place));
        let mut files: Vec<_> = used.clone().map(|place| &place.file).collect();
        files.dedup();
        let one = match self.query {
            Query::Usages { .. } => "usage",
            _ => "place",
        };
        match used.count() {
            0 => format!("no {one}s"),
            used => format!("{} in {}", count(used, one), count(files.len(), "file")),
        }
    }

    pub fn show_lines(&mut self, lines: Vec<String>) {
        if lines.len() == self.places.len() {
            self.lines = lines;
        }
    }

    pub fn show_source(&mut self, file: &Path, source: &mut Option<Result<Source, String>>) {
        self.preview.show(file, source);
    }

    // One line can use a name twice, but it is one place to look at.
    fn arrange(&mut self) {
        self.places
            .dedup_by(|one, other| one.file == other.file && one.line == other.line);
        self.lines.clear();
        self.rows.clear();
        for (index, place) in self.places.iter().enumerate() {
            if index == 0 || self.places[index - 1].file != place.file {
                self.rows.push(Row::File(index));
            }
            self.rows.push(Row::Place(index));
        }
    }

    fn leave_heading(&mut self, is_going_up: bool) {
        if !matches!(self.rows.get(self.list.selected), Some(Row::File(_))) {
            return;
        }
        if is_going_up && self.list.selected > 0 {
            self.list.selected -= 1;
        } else {
            self.list.selected += 1;
        }
    }

    fn selected(&self) -> Option<&Location> {
        match self.rows.get(self.list.selected)? {
            Row::Place(index) => self.places.get(*index),
            Row::File(_) => None,
        }
    }

    fn look(&mut self) -> Vec<Effect> {
        match self.selected().cloned() {
            Some(place) => self.preview.open(&place, None),
            None => Vec::new(),
        }
    }

    pub fn draw(&mut self, frame: &mut Frame, area: Rect, root: &Path, theme: &Theme) {
        let [title, body] =
            Layout::vertical([Constraint::Length(1), Constraint::Min(0)]).areas(area);
        let [side, main] = halves(body, 45, Focus::List);
        fill(frame, title, theme.bar);
        fill(frame, side, theme.side);
        fill(frame, main, theme.base);
        let left = vec![Span::styled(self.title.as_str(), theme.strong)];
        let right = vec![Span::styled(self.summary(), theme.muted)];
        let title = padded(title);
        frame.render_widget(row(left, right, title.width), title);
        if self.is_complete && self.places.is_empty() {
            return note(frame, padded(side), "Nothing uses it", theme);
        }
        let (rows, places, lines) = (&self.rows, &self.places, &self.lines);
        let is_declaration: Vec<_> = places
            .iter()
            .map(|place| self.is_declaration(place))
            .collect();
        let look = ListLook::new(theme, true);
        self.list
            .draw(frame, side, rows.len(), look, |index, width| {
                match rows[index] {
                    Row::File(first) => {
                        let file = &places[first].file;
                        let in_file = places[first..]
                            .iter()
                            .take_while(|place| place.file == *file);
                        file_row(root, file, in_file.count(), width, theme)
                    }
                    Row::Place(index) => {
                        let text = lines.get(index).map_or("", String::as_str);
                        let left = vec![
                            Span::styled(format!("{:>6}  ", places[index].line), theme.faint),
                            Span::raw(printable(text.as_bytes())),
                        ];
                        let right = if is_declaration[index] {
                            vec![Span::styled("declared here", theme.code_keyword)]
                        } else {
                            Vec::new()
                        };
                        row(left, right, width)
                    }
                }
            });
        if main.width > 0 {
            self.preview.draw(frame, main, false, theme);
        }
    }
}

pub fn file_row(
    root: &Path,
    file: &Path,
    places: usize,
    width: u16,
    theme: &Theme,
) -> Line<'static> {
    let path = short_path(root, file);
    let (folder, name) = path.rsplit_once('/').unwrap_or(("", &path));
    let left = vec![
        Span::styled(format!(" {name}"), theme.strong),
        Span::styled(format!("  {folder}"), theme.muted),
    ];
    let right = vec![Span::styled(places.to_string(), theme.muted)];
    row(left, right, width)
}
