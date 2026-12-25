use knockon_protocol::IndexState;
use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::Style;
use ratatui::text::Span;

use crate::app::{App, Connection, Message, Page, Tab};
use crate::dialogs::hints;
use crate::screens::{Focus, distance};
use crate::text::printable;
use crate::theme::Theme;
use crate::widgets::{fill, padded, row};

const ROOM_FOR_PROJECT: u16 = 110;
/// What the keys on the right of the footer take, with a gap.
const ROOM_FOR_REST: usize = 28;

pub fn draw(frame: &mut Frame, app: &mut App, theme: &Theme) {
    let [header, body, footer] = Layout::vertical([
        Constraint::Length(1),
        Constraint::Min(0),
        Constraint::Length(1),
    ])
    .areas(frame.area());

    fill(frame, frame.area(), theme.base);
    draw_header(frame, header, app, theme);
    let is_loading = !matches!(app.index, IndexState::Ready { .. });
    match (app.pages.last_mut(), app.tab) {
        (Some(Page::Blame(page)), _) => page.draw(frame, body, app.now, theme),
        (Some(Page::Code(page)), _) => page.draw(frame, body, &app.root, theme),
        (Some(Page::Places(page)), _) => page.draw(frame, body, &app.root, theme),
        (Some(Page::Preview(page)), _) => page.draw(frame, body, &app.root, theme),
        (Some(Page::Signature(page)), _) => page.draw(frame, body, theme),
        (Some(Page::Run), _) => app.run.draw(frame, body, &app.root, theme),
        (_, Tab::Changes) => app.changes.draw(frame, body, theme),
        (_, Tab::History) => app.history.draw(frame, body, app.now, theme),
        (_, Tab::Branches) => app.branches.draw(frame, body, app.now, theme),
        (_, Tab::Problems) => app.problems.draw(frame, body, &app.root, is_loading, theme),
        (_, Tab::Impact) => app.impact.draw(frame, body, &app.root, is_loading, theme),
        (_, Tab::Nest) => app.nest.draw(frame, body, &app.root, is_loading, theme),
        (_, Tab::Run) => app.run.draw(frame, body, &app.root, theme),
    }
    if let Some(finder) = &mut app.finder {
        finder.draw(frame, body, is_loading, theme);
    }
    draw_footer(frame, footer, app, theme);
    if let Some(dialog) = &app.dialog {
        dialog.draw(frame, body, theme);
    }
}

fn draw_header(frame: &mut Frame, area: Rect, app: &App, theme: &Theme) {
    fill(frame, area, theme.bar);
    let right = state(app, area.width, theme);
    let width = |spans: &[Span]| spans.iter().map(Span::width).sum::<usize>();
    let mut left = tabs(app, true, theme);
    if width(&left) + width(&right) >= usize::from(area.width) {
        left = tabs(app, false, theme);
    }
    frame.render_widget(row(left, right, area.width), area);
}

/// Without room for all names, only the open one has its name.
fn tabs(app: &App, has_room: bool, theme: &Theme) -> Vec<Span<'static>> {
    let mut spans = vec![Span::styled(" knockon  ", theme.accent)];
    for (key, name, count, tab) in [
        ("1", "Changes", app.changes.count(), Tab::Changes),
        ("2", "History", 0, Tab::History),
        ("3", "Branches", 0, Tab::Branches),
        ("4", "Problems", app.problems.count(), Tab::Problems),
        ("5", "Impact", app.impact.count(), Tab::Impact),
        ("6", "Nest", app.nest.count(), Tab::Nest),
        ("7", "Run", app.run.count(), Tab::Run),
    ] {
        let is_open = app.tab == tab;
        let (key_style, style) = if is_open {
            let open = theme.selected.patch(theme.strong);
            (theme.selected.patch(theme.muted), open)
        } else {
            (theme.faint, theme.muted)
        };
        let has_name = has_room || is_open;
        spans.push(Span::styled(format!(" {key} "), key_style));
        spans.push(Span::styled(if has_name { name } else { "" }, style));
        let count_style = match tab {
            Tab::Problems | Tab::Impact | Tab::Nest => style.patch(theme.bad),
            Tab::Run => style.patch(theme.accent),
            Tab::Changes | Tab::History | Tab::Branches => style,
        };
        let count = match (count, has_name) {
            (0, true) => " ".to_owned(),
            (0, false) => String::new(),
            (count, true) => format!(" {count} "),
            (count, false) => format!("{count} "),
        };
        spans.push(Span::styled(count, count_style));
    }
    spans
}

fn state(app: &App, width: u16, theme: &Theme) -> Vec<Span<'static>> {
    let mut right = Vec::new();
    if width >= ROOM_FOR_PROJECT {
        let project = printable(app.project.as_bytes());
        right.push(Span::styled(format!("{project}  "), theme.muted));
    }
    if let Some(head) = &app.head {
        let name = match (&head.branch, &head.commit) {
            (Some(branch), _) => printable(branch.as_bytes()),
            (None, Some(commit)) => format!("at {}", commit.get(..8).unwrap_or(commit)),
            (None, None) => String::new(),
        };
        right.push(Span::raw(name));
        if let Some(upstream) = &head.upstream {
            right.extend(distance(upstream.ahead, upstream.behind, theme));
        }
        right.push(Span::raw("   "));
    }
    let (text, style) = status(app, theme);
    right.push(Span::styled(text, style));
    right.push(Span::raw(" "));
    right
}

fn status(app: &App, theme: &Theme) -> (String, Style) {
    match (&app.connection, &app.index) {
        (Connection::Connecting, _) => ("connecting".to_owned(), theme.muted),
        (Connection::Lost { reason }, _) => (format!("disconnected: {reason}"), theme.bad),
        (_, IndexState::Starting) => ("starting".to_owned(), theme.warn),
        (_, IndexState::Indexing { done, total }) => {
            (format!("indexing {done}/{total} projects"), theme.warn)
        }
        (_, IndexState::Ready { .. }) => ("ready".to_owned(), theme.good),
        (_, IndexState::Failed { reason }) => (format!("failed: {reason}"), theme.bad),
    }
}

fn draw_footer(frame: &mut Frame, area: Rect, app: &App, theme: &Theme) {
    fill(frame, area, theme.bar);
    let area = padded(area);
    let left = match &app.message {
        Some(Message::Done(text)) => vec![Span::styled(printable(text.as_bytes()), theme.good)],
        Some(Message::Problem(text)) => vec![Span::styled(printable(text.as_bytes()), theme.bad)],
        None => {
            let mut keys = keys(app);
            // Half a hint helps nobody.
            while hints(&keys, theme).width() + ROOM_FOR_REST > usize::from(area.width) {
                if keys.pop().is_none() {
                    break;
                }
            }
            hints(&keys, theme).spans
        }
    };
    let right = if app.finder.is_some() || app.is_typing() {
        Vec::new()
    } else {
        hints(&[("f", "find"), ("?", "keys"), ("q", "quit")], theme).spans
    };
    frame.render_widget(row(left, right, area.width), area);
}

/// The few keys that matter most right now. The rest is behind `?`.
fn keys(app: &App) -> Vec<(&'static str, &'static str)> {
    if let Some(finder) = &app.finder {
        return finder.hints();
    }
    match app.pages.last() {
        Some(Page::Blame(page)) if page.shows_commit() => {
            return vec![("n", "next change"), ("esc", "back")];
        }
        Some(Page::Blame(_)) => {
            return vec![("enter", "open commit"), ("e", "edit"), ("esc", "back")];
        }
        Some(Page::Code(_)) => {
            return vec![
                ("enter", "definition"),
                ("u", "usages"),
                ("i", "implementations"),
                ("e", "edit"),
                ("esc", "back"),
                ("R", "rename"),
                ("M", "move"),
                ("P", "parameters"),
                ("t", "test"),
                ("o", "outline"),
            ];
        }
        Some(Page::Places(_)) => {
            return vec![("enter", "open code"), ("e", "edit"), ("esc", "back")];
        }
        Some(Page::Preview(page)) => return page.hints(),
        Some(Page::Signature(page)) => return page.hints(),
        Some(Page::Run) => return app.run.hints(),
        None => {}
    }
    let space = app.changes.space_action().map(|action| ("space", action));
    match (app.tab, app.changes.focus, app.history.focus) {
        (Tab::Changes, Focus::List, _) => {
            let rest = [
                ("c", "commit"),
                ("tab", "diff"),
                ("e", "edit"),
                ("b", "blame"),
            ];
            space
                .map(|space| [space].into_iter().chain(rest).collect())
                .unwrap_or_default()
        }
        (Tab::Changes, Focus::Detail, _) => {
            let rest = [
                ("enter", "open code"),
                ("n", "next"),
                ("e", "edit"),
                ("tab", "files"),
            ];
            space.into_iter().chain(rest).collect()
        }
        (Tab::History, _, Focus::List) => vec![("enter", "open commit")],
        (Tab::History, _, Focus::Detail) => vec![
            ("enter", "open code"),
            ("n", "next change"),
            ("b", "blame"),
            ("e", "edit"),
            ("tab", "commits"),
        ],
        (Tab::Problems, ..) => app.problems.hints(),
        (Tab::Impact, ..) => app.impact.hints(),
        (Tab::Nest, ..) => app.nest.hints(),
        (Tab::Run, ..) => app.run.hints(),
        (Tab::Branches, ..) => vec![("enter", "switch"), ("N", "new branch")],
    }
}
