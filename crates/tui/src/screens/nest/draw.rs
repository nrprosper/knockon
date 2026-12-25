use std::path::Path;

use knockon_protocol::NestPage;
use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Position, Rect};
use ratatui::text::{Line, Span};

use super::entries::{Entry, Kind, Row, note as note_of};
use super::{Nest, Shown};
use crate::screens::{Focus, halves};
use crate::text::{count, printable, short_name};
use crate::theme::Theme;
use crate::widgets::{ListLook, fill, note, padded, row};

/// Room for `OPTIONS` and `MESSAGE`.
const METHOD: usize = 8;

impl Nest {
    pub fn draw(
        &mut self,
        frame: &mut Frame,
        area: Rect,
        root: &Path,
        is_loading: bool,
        theme: &Theme,
    ) {
        let [title, body] =
            Layout::vertical([Constraint::Length(1), Constraint::Min(0)]).areas(area);
        fill(frame, title, theme.bar);
        fill(frame, body, theme.base);
        self.draw_title(frame, padded(title), is_loading, theme);
        if self.entries.is_empty() {
            let text = self.empty_reason(is_loading);
            return note(frame, padded(body), &text, theme);
        }
        let [side, main] = halves(body, 45, self.focus);
        fill(frame, side, theme.side);
        if side.width > 0 {
            let look = ListLook::new(theme, self.focus == Focus::List);
            let (found, entries) = (&self.found, &self.entries);
            self.list
                .draw(frame, side, entries.len(), look, |index, width| {
                    draw_entry(found, &entries[index], width, theme)
                });
        }
        if main.width > 0 {
            let look = ListLook::new(theme, self.focus == Focus::Detail);
            let rows = &self.rows;
            self.details
                .draw(frame, main, rows.len(), look, |index, width| {
                    draw_row(&rows[index], root, width, theme)
                });
        }
    }

    fn draw_title(&self, frame: &mut Frame, area: Rect, is_loading: bool, theme: &Theme) {
        let name = match self.shown {
            Shown::Routes => "Routes",
            Shown::Modules => "Modules",
            Shown::Providers => "Providers",
        };
        let mut left = vec![Span::styled(name, theme.strong)];
        if self.found.last {
            let shown = format!("  {}", self.entries.len());
            left.push(Span::styled(shown, theme.muted));
        }
        let filter = self.filter.text();
        if self.is_typing || !filter.is_empty() {
            left.push(Span::styled("   / ", theme.accent));
            let before: usize = left.iter().map(Span::width).sum();
            left.push(Span::raw(filter));
            if self.is_typing {
                let typed = Span::raw(self.filter.before_cursor()).width();
                let x = u16::try_from(before + typed).unwrap_or(u16::MAX);
                let x = area.x.saturating_add(x).min(area.right().saturating_sub(1));
                frame.set_cursor_position(Position::new(x, area.y));
            }
        }
        let mut right = Vec::new();
        if self.is_running && !is_loading {
            right.push(Span::styled("reading", theme.warn));
        } else if !self.found.missing.is_empty() {
            let text = count(self.found.missing.len(), "missing provider");
            right.push(Span::styled(text, theme.bad));
        }
        frame.render_widget(row(left, right, area.width), area);
    }

    fn empty_reason(&self, is_loading: bool) -> String {
        if let Some(reason) = &self.failure {
            return printable(reason.as_bytes());
        }
        if is_loading {
            return "Waiting for the project to load".to_owned();
        }
        if !self.found.last {
            return "Reading the modules".to_owned();
        }
        if !self.filter.text().trim().is_empty() {
            return "Nothing fits this filter".to_owned();
        }
        let is_nest = !self.found.modules.is_empty() || !self.found.routes.is_empty();
        let nothing = match self.shown {
            _ if !is_nest => "This project has no NestJS modules or controllers",
            Shown::Routes => "No controller has a route",
            Shown::Modules => "No class is a module",
            Shown::Providers => "No module has a provider",
        };
        nothing.to_owned()
    }
}

fn draw_entry<'a>(found: &NestPage, entry: &Entry, width: u16, theme: &Theme) -> Line<'a> {
    let text = |text: &str| Span::raw(printable(text.as_bytes()));
    let mut right = Vec::new();
    let left = match entry.kind {
        Kind::Route(index) => {
            let route = &found.routes[index];
            let method = format!(" {:<METHOD$}", route.method);
            let path = text(&route.path);
            let path = if route.in_app {
                path
            } else {
                path.style(theme.muted)
            };
            vec![Span::styled(method, theme.muted), path]
        }
        Kind::Module(index) => {
            let module = &found.modules[index];
            let missing = found.missing.iter();
            let missing = missing.filter(|missing| missing.module == module.name);
            match missing.count() {
                0 => {}
                missing => right.push(Span::styled(format!("missing {missing}"), theme.bad)),
            }
            vec![Span::raw(" "), text(&module.name)]
        }
        Kind::Provider(module, index) => {
            let module = &found.modules[module];
            let home = format!("  {}", printable(module.name.as_bytes()));
            let token = text(&module.providers[index].token);
            vec![Span::raw(" "), token, Span::styled(home, theme.muted)]
        }
    };
    let note = format!("  {} ", note_of(found, entry.kind));
    right.push(Span::styled(note, theme.muted));
    row(left, right, width)
}

fn draw_row<'a>(shown: &Row, root: &Path, width: u16, theme: &Theme) -> Line<'a> {
    match shown {
        Row::Gap => Line::raw(""),
        Row::Heading(title, length) => {
            let style = if *title == "Missing" {
                theme.bad
            } else {
                theme.strong
            };
            let mut spans = vec![Span::styled(format!(" {title}"), style)];
            if *length > 1 {
                spans.push(Span::styled(format!("  {length}"), theme.muted));
            }
            Line::from(spans)
        }
        Row::Place {
            text,
            note,
            location,
            is_bad,
        } => {
            let mut text = Span::raw(format!("   {}", printable(text.as_bytes())));
            if *is_bad {
                text = text.style(theme.bad);
            }
            let mut left = vec![text];
            if !note.is_empty() {
                left.push(Span::styled(format!("  {note}"), theme.faint));
            }
            let place = location.as_ref().map(|location| {
                let name = short_name(root, &location.file);
                Span::styled(format!("{name}:{} ", location.line), theme.muted)
            });
            row(left, place.into_iter().collect(), width)
        }
    }
}
