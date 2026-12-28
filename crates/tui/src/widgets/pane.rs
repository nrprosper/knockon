use std::path::Path;

use ratatui::Frame;
use ratatui::crossterm::event::{KeyCode, KeyEvent};
use ratatui::layout::{Constraint, Layout, Margin, Rect};
use ratatui::style::Style;
use ratatui::text::{Line, Span};
use ratatui::widgets::{Paragraph, Wrap};

use super::{Document, List, ListLook, Step, fill, row};
use crate::theme::Theme;

const SIDE_STEP: usize = 8;

/// A scrollable view of one document.
#[derive(Debug, Default)]
pub struct Pane {
    pub title: String,
    content: Content,
    list: List,
    shift: usize,
}

#[derive(Debug, Default)]
enum Content {
    #[default]
    Nothing,
    Document(Document),
    Problem(String),
}

impl Pane {
    /// Shows a document. The cursor stays in place when it is the same one, reloaded.
    pub fn show(&mut self, title: String, result: Result<Document, String>) {
        if title != self.title {
            self.list = List::default();
            self.shift = 0;
            // A diff is opened for its changes, not for what surrounds them.
            if let Ok(document) = &result
                && document.is_plain_diff()
            {
                self.list.selected = document.first_change().unwrap_or(0);
            }
        }
        self.title = title;
        self.content = match result {
            Ok(document) => Content::Document(document),
            Err(problem) => Content::Problem(problem),
        };
    }

    pub fn clear(&mut self) {
        *self = Self::default();
    }

    pub fn press(&mut self, key: &KeyEvent) {
        let Content::Document(document) = &self.content else {
            return;
        };
        if let Some(step) = Step::from_key(key) {
            return self.list.step(step, document.len());
        }
        let row = self.list.selected;
        match key.code {
            KeyCode::Char('n') => self.list.selected = document.next_hunk(row).unwrap_or(row),
            KeyCode::Char('p') => self.list.selected = document.previous_hunk(row).unwrap_or(row),
            KeyCode::Char('L') => self.shift += SIDE_STEP,
            KeyCode::Char('H') => self.shift = self.shift.saturating_sub(SIDE_STEP),
            _ => {}
        }
    }

    pub fn document(&self) -> Option<&Document> {
        match &self.content {
            Content::Document(document) => Some(document),
            _ => None,
        }
    }

    pub fn hunk(&self) -> Option<usize> {
        self.document()?.hunk_at(self.list.selected)
    }

    /// The file and line under the cursor.
    pub fn place(&self) -> Option<(&Path, u32)> {
        self.document()?.place(self.list.selected)
    }

    pub fn draw(&mut self, frame: &mut Frame, area: Rect, is_focused: bool, theme: &Theme) {
        let [title, body] =
            Layout::vertical([Constraint::Length(1), Constraint::Min(0)]).areas(area);
        fill(frame, area, theme.base);
        fill(frame, title, theme.bar);
        self.draw_title(frame, padded(title), is_focused, theme);

        let document = match &self.content {
            Content::Nothing => return,
            Content::Problem(problem) => {
                let problem = Paragraph::new(problem.as_str()).style(theme.bad);
                return frame.render_widget(problem.wrap(Wrap { trim: false }), padded(body));
            }
            Content::Document(document) if document.len() == 0 => {
                return note(frame, padded(body), "No text to compare", theme);
            }
            Content::Document(document) => document,
        };
        let current = is_focused
            .then(|| document.hunk_at(self.list.selected))
            .flatten();
        // Without focus there is no cursor, only the text.
        let selected = if is_focused {
            theme.selected
        } else {
            Style::new()
        };
        let look = ListLook {
            selected,
            scroll: theme.faint,
        };
        let shift = self.shift;
        self.list
            .draw(frame, body, document.len(), look, |index, width| {
                let mut line = document.draw_row(index, shift, width.saturating_sub(1), theme);
                // The edge shows which lines a key press would stage.
                let is_current = current.is_some() && document.hunk_at(index) == current;
                let edge = if is_current { "▎" } else { " " };
                line.spans.insert(0, Span::styled(edge, theme.accent));
                line
            });
    }

    fn draw_title(&self, frame: &mut Frame, area: Rect, is_focused: bool, theme: &Theme) {
        let name = if is_focused {
            theme.strong
        } else {
            theme.muted
        };
        let mut left = vec![Span::styled(self.title.as_str(), name)];
        let mut right = Vec::new();
        if let Some(document) = self.document() {
            left.extend(document.total().spans(theme));
            let count = document.diff.hunks.len();
            if let Some(hunk) = self.hunk().filter(|_| is_focused) {
                right.push(Span::styled(
                    format!("{} of {count}", hunk + 1),
                    theme.muted,
                ));
            }
        }
        frame.render_widget(row(left, right, area.width), area);
    }
}

pub fn note(frame: &mut Frame, area: Rect, text: &str, theme: &Theme) {
    frame.render_widget(Line::styled(text.to_owned(), theme.muted), area);
}

pub fn padded(area: Rect) -> Rect {
    area.inner(Margin::new(1, 0))
}
