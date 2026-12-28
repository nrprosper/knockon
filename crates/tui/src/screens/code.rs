use std::path::{Path, PathBuf};

use knockon_protocol::{Location, Query};
use ratatui::Frame;
use ratatui::crossterm::event::{KeyCode, KeyEvent};
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::text::{Line, Span};

use crate::code::Source;
use crate::effect::Effect;
use crate::questions::Topic;
use crate::text::{printable, short_path};
use crate::theme::Theme;
use crate::widgets::{Viewer, fill, padded, row};
use crate::work::Look;

/// One file to read, with everything the engine knows about the name under the cursor.
#[derive(Debug, Default)]
pub struct CodePage {
    viewer: Viewer,
    description: Option<String>,
    described: Option<Location>,
}

impl CodePage {
    pub fn open(place: &Location) -> (Self, Vec<Effect>) {
        let mut page = Self::default();
        let effects = page.viewer.open(place, None);
        (page, effects)
    }

    /// Returns `None` when the page should close.
    pub fn press(&mut self, key: &KeyEvent, root: &Path) -> Option<Vec<Effect>> {
        let is_plain = key.modifiers.is_empty();
        Some(match key.code {
            KeyCode::Esc => return None,
            KeyCode::Enter => {
                self.ask(|file, line, column| Query::Definition { file, line, column })
            }
            KeyCode::Char('d') if is_plain => {
                self.ask(|file, line, column| Query::Definition { file, line, column })
            }
            KeyCode::Char('u') if is_plain => {
                self.ask(|file, line, column| Query::Usages { file, line, column })
            }
            KeyCode::Char('i') if is_plain => {
                self.ask(|file, line, column| Query::Implementations { file, line, column })
            }
            KeyCode::Char('o') if is_plain => vec![Effect::OpenOutline(self.file())],
            KeyCode::Char('R') => {
                let name = self.name();
                name.map(|(name, place)| Effect::AskName(name, place))
                    .into_iter()
                    .collect()
            }
            KeyCode::Char('M') => vec![Effect::AskPath(self.file())],
            KeyCode::Char('P') => {
                let place = self.name().map(|(_, place)| place);
                let query = place.map(|Location { file, line, column }| Query::Signature {
                    file,
                    line,
                    column,
                });
                query
                    .map(|query| Effect::Ask(Topic::Signature, query))
                    .into_iter()
                    .collect()
            }
            KeyCode::Char('t') if is_plain => {
                let line = Some(self.viewer.line());
                vec![Effect::Test {
                    file: self.file(),
                    line,
                }]
            }
            KeyCode::Char('T') => vec![Effect::Test {
                file: self.file(),
                line: None,
            }],
            KeyCode::Char('e') if is_plain => vec![Effect::Edit {
                file: self.file(),
                line: self.viewer.line(),
            }],
            KeyCode::Char('b') if is_plain => match self.file().strip_prefix(root) {
                Ok(file) => vec![Effect::Look(Look::Blame(file.to_owned(), None))],
                Err(_) => Vec::new(),
            },
            _ => {
                self.viewer.press(key);
                self.describe()
            }
        })
    }

    pub fn show_source(
        &mut self,
        file: &Path,
        source: &mut Option<Result<Source, String>>,
    ) -> Vec<Effect> {
        if !self.viewer.show(file, source) {
            return Vec::new();
        }
        self.described = None;
        self.describe()
    }

    pub fn show_description(&mut self, text: Option<String>) {
        self.description = text;
    }

    /// Reads the file again and keeps the place.
    pub fn refresh(&self) -> Vec<Effect> {
        self.viewer.reload()
    }

    /// Goes along with a file or folder that was moved.
    pub fn follow(&mut self, from: &Path, to: &Path) {
        self.viewer.follow(from, to);
        self.described = None;
    }

    pub fn name(&self) -> Option<(String, Location)> {
        let (name, place) = self.viewer.name()?;
        Some((name.to_owned(), place))
    }

    fn file(&self) -> PathBuf {
        self.viewer.file().unwrap_or(Path::new("")).to_owned()
    }

    fn ask(&self, query: impl Fn(PathBuf, u32, u32) -> Query) -> Vec<Effect> {
        let Some((name, place)) = self.name() else {
            return Vec::new();
        };
        let query = query(place.file.clone(), place.line, place.column);
        vec![Effect::Find { name, place, query }]
    }

    fn describe(&mut self) -> Vec<Effect> {
        let place = self.viewer.name().map(|(_, place)| place);
        if place == self.described {
            return Vec::new();
        }
        self.described.clone_from(&place);
        let Some(Location { file, line, column }) = place else {
            self.description = None;
            return vec![Effect::Drop(Topic::Describe)];
        };
        let query = Query::Describe { file, line, column };
        vec![Effect::Ask(Topic::Describe, query)]
    }

    pub fn draw(&mut self, frame: &mut Frame, area: Rect, root: &Path, theme: &Theme) {
        let [title, body, info] = Layout::vertical([
            Constraint::Length(1),
            Constraint::Min(0),
            Constraint::Length(2),
        ])
        .areas(area);
        fill(frame, area, theme.base);
        fill(frame, title, theme.bar);
        fill(frame, info, theme.side);
        let path = short_path(root, &self.file());
        let left = vec![Span::styled(path, theme.strong)];
        let right = vec![Span::styled(
            format!("line {}", self.viewer.line()),
            theme.muted,
        )];
        let title = padded(title);
        frame.render_widget(row(left, right, title.width), title);
        self.viewer.draw(frame, body, true, theme);
        self.draw_description(frame, padded(info), theme);
    }

    // The type comes first and the documentation follows, one line of each.
    fn draw_description(&self, frame: &mut Frame, area: Rect, theme: &Theme) {
        let Some(text) = &self.description else {
            return;
        };
        let (signature, rest) = text.split_once("\n\n").unwrap_or((text, ""));
        let mut signature = signature.split_whitespace().collect::<Vec<_>>().join(" ");
        signature = printable(signature.as_bytes());
        let documentation = rest.split_whitespace().collect::<Vec<_>>().join(" ");
        let documentation = printable(documentation.as_bytes());
        let lines = [
            row(vec![Span::raw(signature)], Vec::new(), area.width),
            row(
                vec![Span::styled(documentation, theme.muted)],
                Vec::new(),
                area.width,
            ),
        ];
        for (y, line) in (area.y..area.bottom()).zip(lines) {
            let area = Rect {
                y,
                height: 1,
                ..area
            };
            frame.render_widget::<Line>(line, area);
        }
    }
}
