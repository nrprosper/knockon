use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use knockon_protocol::{Location, OutlineSymbol, Query, Symbol, SymbolKind};
use ratatui::Frame;
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::Style;
use ratatui::text::{Line, Span};
use ratatui::widgets::Clear;

use super::{Focus, halves};
use crate::code::Source;
use crate::effect::Effect;
use crate::fuzzy::Match;
use crate::questions::Topic;
use crate::text::{printable, short_path};
use crate::theme::Theme;
use crate::widgets::{Input, List, ListLook, Step, Viewer, fill, note, padded, row};
use crate::work::{Files, Look};

/// Finds a file, a symbol of the project, or a symbol of one file by typing a part of its name.
#[derive(Debug)]
pub struct Finder {
    root: PathBuf,
    kind: Kind,
    input: Input,
    list: List,
    preview: Viewer,
    files: Arc<Files>,
    is_searching: bool,
    /// Enter was pressed before the results were there.
    opens_first: bool,
}

#[derive(Debug)]
enum Kind {
    Files(Vec<Match>),
    Symbols {
        found: Option<Vec<Symbol>>,
        is_partial: bool,
    },
    Outline {
        file: PathBuf,
        symbols: Option<Vec<OutlineSymbol>>,
        shown: Vec<usize>,
    },
}

impl Finder {
    pub fn files(root: PathBuf, files: Arc<Files>) -> (Self, Vec<Effect>) {
        let mut finder = Self::new(root, Kind::Files(Vec::new()), files);
        let mut effects = finder.search();
        effects.push(Effect::Look(Look::Files));
        (finder, effects)
    }

    pub fn symbols(root: PathBuf, files: Arc<Files>) -> Self {
        Self::new(root, Kind::no_symbols(), files)
    }

    pub fn outline(root: PathBuf, files: Arc<Files>, file: PathBuf) -> (Self, Vec<Effect>) {
        let query = Query::Outline { file: file.clone() };
        let kind = Kind::Outline {
            file,
            symbols: None,
            shown: Vec::new(),
        };
        let finder = Self::new(root, kind, files);
        (finder, vec![Effect::Ask(Topic::Outline, query)])
    }

    fn new(root: PathBuf, kind: Kind, files: Arc<Files>) -> Self {
        Self {
            root,
            kind,
            input: Input::default(),
            list: List::default(),
            preview: Viewer::default(),
            files,
            is_searching: false,
            opens_first: false,
        }
    }

    /// Returns `None` when the finder should close.
    pub fn press(&mut self, key: &KeyEvent) -> Option<Vec<Effect>> {
        self.opens_first = key.code == KeyCode::Enter && self.is_searching;
        if self.opens_first {
            return Some(Vec::new());
        }
        let is_control = key.modifiers.contains(KeyModifiers::CONTROL);
        let step = match key.code {
            KeyCode::Esc => return None,
            KeyCode::Enter => return Some(self.place().map(Effect::Open).into_iter().collect()),
            KeyCode::Tab => return Some(self.switch()),
            KeyCode::Up => Some(Step::Up),
            KeyCode::Down => Some(Step::Down),
            KeyCode::PageUp => Some(Step::PageUp),
            KeyCode::PageDown => Some(Step::PageDown),
            KeyCode::Char('p' | 'k') if is_control => Some(Step::Up),
            KeyCode::Char('n' | 'j') if is_control => Some(Step::Down),
            _ => None,
        };
        if let Some(step) = step {
            self.list.step(step, self.len());
            return Some(self.look());
        }
        let before = self.input.text();
        self.input.press(key);
        if self.input.text() == before {
            return Some(Vec::new());
        }
        Some(self.search())
    }

    pub fn paste(&mut self, text: &str) -> Vec<Effect> {
        self.opens_first = false;
        self.input.insert(text);
        self.search()
    }

    // What was typed stays, because a name that isn't a file is often a symbol.
    fn switch(&mut self) -> Vec<Effect> {
        self.kind = match self.kind {
            Kind::Files(_) => Kind::no_symbols(),
            Kind::Symbols { .. } => Kind::Files(Vec::new()),
            Kind::Outline { .. } => return Vec::new(),
        };
        self.preview.clear();
        self.search()
    }

    fn search(&mut self) -> Vec<Effect> {
        let text = self.input.text().trim().to_owned();
        self.is_searching = match self.kind {
            Kind::Files(_) => true,
            Kind::Symbols { .. } => !text.is_empty(),
            Kind::Outline { .. } => false,
        };
        match &self.kind {
            Kind::Files(_) => {
                let text = split_line(&text).0.to_owned();
                vec![Effect::Look(Look::Match(Arc::clone(&self.files), text))]
            }
            Kind::Symbols { .. } if text.is_empty() => {
                self.kind = Kind::no_symbols();
                self.preview.clear();
                vec![Effect::Drop(Topic::Symbols)]
            }
            Kind::Symbols { .. } => vec![Effect::Ask(Topic::Symbols, Query::Symbols { text })],
            Kind::Outline { .. } => self.filter_outline(),
        }
    }

    pub fn update_files(&mut self, files: Arc<Files>) -> Vec<Effect> {
        if files == self.files {
            return Vec::new();
        }
        self.files = files;
        match self.kind {
            Kind::Files(_) => self.search(),
            _ => Vec::new(),
        }
    }

    /// The search ended without an answer.
    pub fn stop(&mut self) {
        self.is_searching = false;
        self.opens_first = false;
    }

    fn show_results(&mut self) -> Vec<Effect> {
        self.list = List::default();
        self.is_searching = false;
        if std::mem::take(&mut self.opens_first)
            && let Some(place) = self.place()
        {
            return vec![Effect::Open(place)];
        }
        self.look()
    }

    pub fn show_matches(
        &mut self,
        files: &Arc<Files>,
        text: &str,
        matches: Vec<Match>,
    ) -> Vec<Effect> {
        let typed = self.input.text();
        let Kind::Files(shown) = &mut self.kind else {
            return Vec::new();
        };
        if split_line(typed.trim()).0 != text || !Arc::ptr_eq(files, &self.files) {
            return Vec::new();
        }
        *shown = matches;
        self.show_results()
    }

    pub fn show_symbols(&mut self, symbols: Vec<Symbol>, partial: bool) -> Vec<Effect> {
        let Kind::Symbols { found, is_partial } = &mut self.kind else {
            return Vec::new();
        };
        *found = Some(symbols);
        *is_partial = partial;
        self.show_results()
    }

    pub fn show_outline(&mut self, found: Vec<OutlineSymbol>) -> Vec<Effect> {
        if let Kind::Outline { symbols, .. } = &mut self.kind {
            *symbols = Some(found);
        }
        self.filter_outline()
    }

    fn filter_outline(&mut self) -> Vec<Effect> {
        let text = self.input.text().trim().to_lowercase();
        if let Kind::Outline { symbols, shown, .. } = &mut self.kind {
            let symbols = symbols.iter().flatten().enumerate();
            let fits = |symbol: &OutlineSymbol| symbol.name.to_lowercase().contains(&text);
            *shown = symbols
                .filter(|(_, symbol)| fits(symbol))
                .map(|(index, _)| index)
                .collect();
        }
        self.list = List::default();
        self.look()
    }

    pub fn show_source(&mut self, file: &Path, source: &mut Option<Result<Source, String>>) {
        self.preview.show(file, source);
    }

    fn len(&self) -> usize {
        match &self.kind {
            Kind::Files(matches) => matches.len(),
            Kind::Symbols { found, .. } => found.as_ref().map_or(0, Vec::len),
            Kind::Outline { shown, .. } => shown.len(),
        }
    }

    fn place(&self) -> Option<Location> {
        let selected = self.list.selected;
        match &self.kind {
            Kind::Files(matches) => {
                let file = self.files.paths.get(matches.get(selected)?.index)?;
                Some(Location {
                    file: self.root.join(file),
                    line: split_line(self.input.text().trim()).1.unwrap_or(1),
                    column: 1,
                })
            }
            Kind::Symbols { found, .. } => Some(found.as_ref()?.get(selected)?.location.clone()),
            Kind::Outline {
                file,
                symbols,
                shown,
            } => {
                let symbol = symbols.as_ref()?.get(*shown.get(selected)?)?;
                Some(Location {
                    file: file.clone(),
                    line: symbol.line,
                    column: symbol.column,
                })
            }
        }
    }

    fn look(&mut self) -> Vec<Effect> {
        let Some(place) = self.place() else {
            self.preview.clear();
            return Vec::new();
        };
        self.preview.open(&place, None)
    }

    pub fn hints(&self) -> Vec<(&'static str, &'static str)> {
        match self.kind {
            Kind::Files(_) => vec![("enter", "open"), ("tab", "symbols"), ("esc", "close")],
            Kind::Symbols { .. } => vec![("enter", "open"), ("tab", "files"), ("esc", "close")],
            Kind::Outline { .. } => vec![("enter", "go"), ("esc", "close")],
        }
    }

    pub fn draw(&mut self, frame: &mut Frame, area: Rect, is_loading: bool, theme: &Theme) {
        let [bar, body] = Layout::vertical([Constraint::Length(1), Constraint::Min(0)]).areas(area);
        let [side, main] = halves(body, 45, Focus::List);
        frame.render_widget(Clear, area);
        fill(frame, bar, theme.selected);
        fill(frame, side, theme.side);
        fill(frame, main, theme.base);
        self.draw_input(frame, padded(bar), theme);
        if self.len() == 0 {
            note(frame, padded(side), self.empty_reason(is_loading), theme);
        } else {
            self.draw_list(frame, side, theme);
        }
        if main.width > 0 && self.len() > 0 {
            self.draw_preview(frame, main, theme);
        }
    }

    fn draw_input(&self, frame: &mut Frame, area: Rect, theme: &Theme) {
        let (label, count) = match &self.kind {
            Kind::Files(_) => ("Find file", self.files.names.len()),
            Kind::Symbols { .. } => ("Find symbol", 0),
            Kind::Outline { .. } => ("In this file", 0),
        };
        let label = format!("{label}  ");
        let start = u16::try_from(label.len() + Span::raw(self.input.before_cursor()).width());
        let text = printable(self.input.text().as_bytes());
        let left = vec![
            Span::styled(label, theme.muted),
            Span::styled(text, theme.strong),
        ];
        let mut right = Vec::new();
        if matches!(
            self.kind,
            Kind::Symbols {
                is_partial: true,
                ..
            }
        ) {
            right.push(Span::styled(
                "first 256, type more for the rest",
                theme.muted,
            ));
        } else if count > 0 {
            right.push(Span::styled(format!("{count} files"), theme.muted));
        }
        frame.render_widget(row(left, right, area.width), area);
        let x = area.x + start.unwrap_or(0).min(area.width.saturating_sub(1));
        frame.set_cursor_position((x, area.y));
    }

    fn empty_reason(&self, is_loading: bool) -> &'static str {
        match &self.kind {
            _ if is_loading => "Waiting for the project to load",
            Kind::Files(_) => "No file fits",
            Kind::Symbols { .. } if self.input.text().trim().is_empty() => {
                "Type a part of a name: a class, function, method or variable"
            }
            Kind::Symbols { found: None, .. } | Kind::Outline { symbols: None, .. } => "",
            Kind::Symbols { .. } => "No symbol fits",
            Kind::Outline { .. } => "Nothing in this file fits",
        }
    }

    fn draw_list(&mut self, frame: &mut Frame, area: Rect, theme: &Theme) {
        let look = ListLook::new(theme, true);
        let length = self.len();
        let is_filtered = !self.input.text().trim().is_empty();
        let (kind, files) = (&self.kind, &self.files);
        self.list
            .draw(frame, area, length, look, |index, width| match kind {
                Kind::Files(matches) => {
                    let found = &matches[index];
                    let name = files.names.get(found.index).map_or("", String::as_str);
                    row(path_spans(name, &found.bytes, theme), Vec::new(), width)
                }
                Kind::Symbols { found, .. } => {
                    let symbol = &found.as_deref().unwrap_or_default()[index];
                    symbol_row(symbol, width, theme)
                }
                Kind::Outline { symbols, shown, .. } => {
                    let symbol = &symbols.as_deref().unwrap_or_default()[shown[index]];
                    let depth = if is_filtered {
                        0
                    } else {
                        symbol.depth as usize
                    };
                    let name = printable(symbol.name.as_bytes());
                    let left = vec![Span::raw(format!(" {}{name}", "  ".repeat(depth)))];
                    let right = vec![Span::styled(word(symbol.kind), theme.muted)];
                    row(left, right, width)
                }
            });
    }

    fn draw_preview(&mut self, frame: &mut Frame, area: Rect, theme: &Theme) {
        let [title, body] =
            Layout::vertical([Constraint::Length(1), Constraint::Min(0)]).areas(area);
        fill(frame, title, theme.bar);
        if let Some(file) = self.preview.file() {
            note(frame, padded(title), &short_path(&self.root, file), theme);
        }
        self.preview.draw(frame, body, false, theme);
    }
}

impl Kind {
    fn no_symbols() -> Self {
        Self::Symbols {
            found: None,
            is_partial: false,
        }
    }
}

fn symbol_row(symbol: &Symbol, width: u16, theme: &Theme) -> Line<'static> {
    let mut left = vec![Span::raw(format!(" {}", printable(symbol.name.as_bytes())))];
    if let Some(container) = &symbol.container {
        let container = printable(container.as_bytes());
        left.push(Span::styled(format!("  {container}"), theme.muted));
    }
    let file = symbol.location.file.file_name().unwrap_or_default();
    let file = printable(file.as_encoded_bytes());
    let right = vec![
        Span::styled(format!("{file}  "), theme.muted),
        Span::styled(word(symbol.kind), theme.code_keyword),
    ];
    row(left, right, width)
}

// The file name comes first, and the letters that fit stand out.
fn path_spans(path: &str, bytes: &[usize], theme: &Theme) -> Vec<Span<'static>> {
    let name = path.rfind('/').map_or(0, |slash| slash + 1);
    let mut spans = vec![Span::raw(" ")];
    spans.extend(marked(path, name..path.len(), bytes, Style::new(), theme));
    spans.push(Span::raw("  "));
    let folder = 0..name.saturating_sub(1);
    spans.extend(marked(path, folder, bytes, theme.muted, theme));
    spans
}

fn marked(
    path: &str,
    range: Range<usize>,
    bytes: &[usize],
    plain: Style,
    theme: &Theme,
) -> Vec<Span<'static>> {
    let mut spans: Vec<Span<'static>> = Vec::new();
    for (byte, letter) in path[range.clone()].char_indices() {
        let is_match = bytes.contains(&(range.start + byte));
        let style = if is_match { theme.accent } else { plain };
        let letter = if letter.is_control() { '·' } else { letter };
        match spans.last_mut() {
            Some(last) if last.style == style => last.content.to_mut().push(letter),
            _ => spans.push(Span::styled(letter.to_string(), style)),
        }
    }
    spans
}

pub fn word(kind: SymbolKind) -> &'static str {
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
        SymbolKind::Other => "",
    }
}

/// `users.ts:42` means line 42.
fn split_line(text: &str) -> (&str, Option<u32>) {
    match text.split_once(':') {
        Some((name, line)) => (name, line.parse().ok()),
        None => (text, None),
    }
}
