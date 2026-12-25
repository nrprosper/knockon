use std::path::Path;

use knockon_run::{Exit, Size};
use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::Style;
use ratatui::text::{Line, Span};

use super::Run;
use super::rows::{Row, title};
use super::session::{Session, State};
use crate::screens::{Focus, halves};
use crate::text::{printable, short_path};
use crate::theme::Theme;
use crate::widgets::{ListLook, draw_screen, fill, note, padded, row};

const LIST_PERCENT: u16 = 32;
const MOST_BESIDE: usize = 4;

impl Run {
    pub fn draw(&mut self, frame: &mut Frame, area: Rect, root: &Path, theme: &Theme) {
        // Someone who types looks at the terminal, which may be all that fits.
        let focus = if self.is_in_program {
            Focus::Detail
        } else {
            self.focus
        };
        let [side, main] = halves(area, LIST_PERCENT, focus);
        fill(frame, side, theme.side);
        fill(frame, main, theme.base);
        if side.width > 0 {
            self.draw_list(frame, side, root, theme);
        }
        if main.width > 0 {
            self.draw_terminals(frame, main, root, theme);
        }
    }

    fn draw_list(&mut self, frame: &mut Frame, area: Rect, root: &Path, theme: &Theme) {
        let has_filter = self.is_filtering || !self.filter.text().is_empty();
        let [filter, area] =
            Layout::vertical([Constraint::Length(has_filter.into()), Constraint::Min(0)])
                .areas(area);
        if has_filter {
            self.draw_filter(frame, filter, theme);
        }
        if self.rows.is_empty() {
            let text = match &self.failure {
                Some(reason) => reason.as_str(),
                None if !self.is_loaded => "Looking for scripts",
                None if has_filter => "No script fits",
                None => "No scripts in a package.json",
            };
            return note(frame, padded(area), text, theme);
        }
        let is_focused = self.focus == Focus::List && !self.is_in_program;
        let look = ListLook::new(theme, is_focused);
        let (sessions, packages, rows) = (&self.sessions, &self.packages, &self.rows);
        self.list
            .draw(frame, area, rows.len(), look, |index, width| {
                let indent = Span::raw("  ");
                let (left, right) = match rows[index] {
                    Row::Gap => (Vec::new(), Vec::new()),
                    Row::Started => (vec![Span::styled(" Started", theme.muted)], Vec::new()),
                    Row::Package(package) => {
                        let title = printable(title(&packages[package]).as_bytes());
                        (
                            vec![Span::styled(format!(" {title}"), theme.muted)],
                            Vec::new(),
                        )
                    }
                    Row::Script(package, script) => {
                        let script = &packages[package].scripts[script];
                        let name = printable(script.name.as_bytes());
                        let command = printable(script.command.as_bytes());
                        let command = Span::styled(format!("  {command}"), theme.faint);
                        (vec![indent, name.into(), command], Vec::new())
                    }
                    Row::Broken(package) => {
                        let problem = packages[package].problem.as_deref().unwrap_or_default();
                        let text = format!("package.json: {}", printable(problem.as_bytes()));
                        (vec![indent, Span::styled(text, theme.bad)], Vec::new())
                    }
                    Row::Session(session) => {
                        let session = &sessions[session];
                        let mut left = vec![indent, title_of(session).into()];
                        if let Some(folder) = folder_of(session, root) {
                            left.push(Span::styled(format!("  {folder}"), theme.faint));
                        }
                        (left, vec![state_of(session, theme), Span::raw(" ")])
                    }
                };
                row(left, right, width)
            });
    }

    fn draw_filter(&self, frame: &mut Frame, area: Rect, theme: &Theme) {
        fill(frame, area, theme.bar);
        let area = padded(area);
        let text = Span::raw(printable(self.filter.text().as_bytes()));
        let line = Line::from(vec![Span::styled("/", theme.accent), text]);
        frame.render_widget(line, area);
        if self.is_filtering {
            let before = Span::raw(self.filter.before_cursor()).width() + 1;
            let x = area.x + u16::try_from(before).unwrap_or(0);
            frame.set_cursor_position((x.min(area.right()), area.y));
        }
    }

    fn draw_terminals(&mut self, frame: &mut Frame, area: Rect, root: &Path, theme: &Theme) {
        let current = self.current();
        let kept = |index: &usize| self.sessions[*index].is_kept || Some(*index) == current;
        let mut shown: Vec<_> = (0..self.sessions.len()).filter(kept).collect();
        // The one in use always fits.
        while shown.len() > MOST_BESIDE {
            let first = shown.iter().position(|index| Some(*index) != current);
            shown.remove(first.unwrap_or(0));
        }
        if shown.is_empty() {
            let text = "Run a script with enter, or open a terminal with t";
            return note(frame, padded(area), text, theme);
        }
        let areas = Layout::vertical(shown.iter().map(|_| Constraint::Fill(1))).split(area);
        for (index, area) in shown.into_iter().zip(areas.iter()) {
            let is_current = Some(index) == current;
            let is_focused = is_current && (self.focus == Focus::Detail || self.is_in_program);
            let [bar, body] =
                Layout::vertical([Constraint::Length(1), Constraint::Min(0)]).areas(*area);
            draw_title(frame, bar, &self.sessions[index], root, is_focused, theme);
            let body = padded(body);
            let size = Size {
                rows: body.height,
                columns: body.width,
            };
            if size.rows == 0 || size.columns == 0 {
                continue;
            }
            if is_current {
                self.size = size;
            }
            let has_cursor = is_current && self.is_in_program;
            draw_session(frame, body, &self.sessions[index], size, has_cursor, theme);
        }
    }
}

fn draw_title(
    frame: &mut Frame,
    area: Rect,
    session: &Session,
    root: &Path,
    is_focused: bool,
    theme: &Theme,
) {
    fill(frame, area, theme.bar);
    let area = padded(area);
    let name = if is_focused {
        theme.strong
    } else {
        theme.muted
    };
    let shown = printable(session.program.shown.as_bytes());
    let mut left = vec![Span::styled(shown, name)];
    if let Some(folder) = folder_of(session, root) {
        left.push(Span::styled(format!("  {folder}"), theme.faint));
    }
    let mut right = Vec::new();
    if let Some(terminal) = &session.terminal {
        let rows = terminal.look().scrolled();
        if rows > 0 {
            right.push(Span::styled(format!("{rows} more below   "), theme.warn));
        }
    }
    right.push(state_of(session, theme));
    frame.render_widget(row(left, right, area.width), area);
}

fn draw_session(
    frame: &mut Frame,
    area: Rect,
    session: &Session,
    size: Size,
    has_cursor: bool,
    theme: &Theme,
) {
    if let State::Failed(reason) = &session.state {
        let reason = printable(reason.as_bytes());
        return frame.render_widget(Line::styled(reason, theme.bad), area);
    }
    let Some(terminal) = &session.terminal else {
        return;
    };
    terminal.resize(size);
    let screen = terminal.look();
    draw_screen(frame, area, &screen, session.mark().as_ref(), theme);
    if let Some((row, column)) = screen.cursor().filter(|_| has_cursor) {
        let (x, y) = (area.x + column, area.y + row);
        if x < area.right() && y < area.bottom() {
            frame.set_cursor_position((x, y));
        }
    }
}

fn title_of(session: &Session) -> String {
    printable(session.program.title.as_bytes())
}

/// Nothing for the folder of the project itself.
fn folder_of(session: &Session, root: &Path) -> Option<String> {
    let folder = &session.program.folder;
    (folder != root).then(|| short_path(root, folder))
}

fn state_of(session: &Session, theme: &Theme) -> Span<'static> {
    let (text, style): (String, Style) = match &session.state {
        State::Running if session.is_asked_to_stop => ("stopping".to_owned(), theme.warn),
        State::Running => ("running".to_owned(), theme.accent),
        State::Failed(_) => ("didn't start".to_owned(), theme.bad),
        State::Ended(..) if session.is_asked_to_stop => ("stopped".to_owned(), theme.muted),
        State::Ended(exit, seconds) if exit.is_success() => (took(*seconds), theme.good),
        State::Ended(Exit::Code(code), _) => (format!("exit {code}"), theme.bad),
        State::Ended(Exit::Signal(signal), _) => (format!("signal {signal}"), theme.bad),
    };
    Span::styled(text, style)
}

fn took(seconds: i64) -> String {
    match seconds {
        ..1 => "done".to_owned(),
        1..60 => format!("done in {seconds}s"),
        _ => format!("done in {}m {}s", seconds / 60, seconds % 60),
    }
}
