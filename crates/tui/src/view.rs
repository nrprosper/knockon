use knockon_protocol::IndexState;
use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::Style;
use ratatui::text::Span;

use crate::app::{App, Connection, Message, Tab};
use crate::dialogs::hints;
use crate::screens::{Focus, distance};
use crate::text::printable;
use crate::theme::Theme;
use crate::widgets::{fill, padded, row};

const ROOM_FOR_PROJECT: u16 = 90;

pub fn draw(frame: &mut Frame, app: &mut App, theme: &Theme) {
    let [header, body, footer] = Layout::vertical([
        Constraint::Length(1),
        Constraint::Min(0),
        Constraint::Length(1),
    ])
    .areas(frame.area());

    fill(frame, frame.area(), theme.base);
    draw_header(frame, header, app, theme);
    match (&mut app.blame, app.tab) {
        (Some(page), _) => page.draw(frame, body, app.now, theme),
        (_, Tab::Changes) => app.changes.draw(frame, body, theme),
        (_, Tab::History) => app.history.draw(frame, body, app.now, theme),
        (_, Tab::Branches) => app.branches.draw(frame, body, app.now, theme),
    }
    draw_footer(frame, footer, app, theme);
    if let Some(dialog) = &app.dialog {
        dialog.draw(frame, body, theme);
    }
}

fn draw_header(frame: &mut Frame, area: Rect, app: &App, theme: &Theme) {
    fill(frame, area, theme.bar);
    let mut left = vec![Span::styled(" knockon  ", theme.accent)];
    let count = match app.changes.count() {
        0 => String::new(),
        count => format!(" {count}"),
    };
    for (key, name, count, tab) in [
        ("1", "Changes", count, Tab::Changes),
        ("2", "History", String::new(), Tab::History),
        ("3", "Branches", String::new(), Tab::Branches),
    ] {
        let (key_style, style) = if app.tab == tab {
            let open = theme.selected.patch(theme.strong);
            (theme.selected.patch(theme.muted), open)
        } else {
            (theme.faint, theme.muted)
        };
        left.push(Span::styled(format!(" {key} "), key_style));
        left.push(Span::styled(format!("{name}{count} "), style));
    }

    let mut right = Vec::new();
    if area.width >= ROOM_FOR_PROJECT {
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
    frame.render_widget(row(left, right, area.width), area);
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
        None => hints(&keys(app), theme).spans,
    };
    let right = hints(&[("?", "keys"), ("q", "quit")], theme).spans;
    frame.render_widget(row(left, right, area.width), area);
}

/// The few keys that matter most right now. The rest is behind `?`.
fn keys(app: &App) -> Vec<(&'static str, &'static str)> {
    if let Some(page) = &app.blame {
        return if page.shows_commit() {
            vec![("n", "next change"), ("esc", "back")]
        } else {
            vec![("enter", "open commit"), ("e", "edit"), ("esc", "back")]
        };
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
                ("n", "next"),
                ("p", "previous"),
                ("e", "edit"),
                ("tab", "files"),
            ];
            space.into_iter().chain(rest).collect()
        }
        (Tab::History, _, Focus::List) => vec![("enter", "open commit")],
        (Tab::History, _, Focus::Detail) => vec![
            ("n", "next change"),
            ("b", "blame"),
            ("e", "edit"),
            ("tab", "commits"),
        ],
        (Tab::Branches, ..) => vec![("enter", "switch"), ("N", "new branch")],
    }
}
