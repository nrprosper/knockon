use knockon_protocol::IndexState;
use ratatui::Frame;
use ratatui::layout::{Alignment, Constraint, Layout, Rect};
use ratatui::style::Style;
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Clear, Paragraph};

use crate::app::{App, Connection};
use crate::theme;

const KEYS: [(&str, &str); 3] = [("?", "help"), ("Esc", "close"), ("q", "quit")];

pub fn draw(frame: &mut Frame, app: &App) {
    let [header, body, footer] = Layout::vertical([
        Constraint::Length(1),
        Constraint::Min(0),
        Constraint::Length(1),
    ])
    .areas(frame.area());

    let title = Line::from(vec![
        Span::styled(" knockon ", theme::TITLE),
        Span::styled(app.project.as_str(), theme::MUTED),
    ]);
    frame.render_widget(title, header);
    let (text, style) = status(app);
    frame.render_widget(
        Line::styled(format!("{text} "), style).alignment(Alignment::Right),
        header,
    );

    frame.render_widget(Block::bordered().border_style(theme::MUTED), body);
    draw_welcome(frame, body);
    frame.render_widget(key_hints(), footer);
    if app.shows_help {
        draw_help(frame, body);
    }
}

fn status(app: &App) -> (String, Style) {
    match (&app.connection, &app.index) {
        (Connection::Connecting, _) => ("connecting".to_owned(), theme::BUSY),
        (Connection::Lost { reason }, _) => (format!("disconnected: {reason}"), theme::BAD),
        (_, IndexState::Starting) => ("starting".to_owned(), theme::BUSY),
        (_, IndexState::Indexing { done, total }) => {
            (format!("indexing {done}/{total} projects"), theme::BUSY)
        }
        (_, IndexState::Ready { files, .. }) => (format!("ready, {files} files"), theme::GOOD),
        (_, IndexState::Failed { reason }) => (format!("failed: {reason}"), theme::BAD),
    }
}

fn draw_welcome(frame: &mut Frame, body: Rect) {
    let area = centered(body, 44, 1);
    let text = Line::styled("Changed files will appear here.", theme::MUTED);
    frame.render_widget(text.alignment(Alignment::Center), area);
}

fn draw_help(frame: &mut Frame, body: Rect) {
    let lines: Vec<_> = KEYS
        .iter()
        .map(|(key, action)| {
            Line::from(vec![
                Span::styled(format!(" {key:<5}"), theme::KEY),
                Span::raw(*action),
            ])
        })
        .collect();
    let area = centered(body, 24, 5);
    frame.render_widget(Clear, area);
    frame.render_widget(
        Paragraph::new(lines).block(Block::bordered().title(" Keys ")),
        area,
    );
}

fn key_hints() -> Line<'static> {
    let hints = KEYS
        .iter()
        .filter(|(key, _)| *key != "Esc")
        .flat_map(|(key, action)| {
            [
                Span::styled(format!(" {key} "), theme::KEY),
                Span::styled(*action, theme::MUTED),
            ]
        });
    Line::from_iter(hints)
}

fn centered(area: Rect, width: u16, height: u16) -> Rect {
    let (width, height) = (width.min(area.width), height.min(area.height));
    Rect {
        x: area.x + (area.width - width) / 2,
        y: area.y + (area.height - height) / 2,
        width,
        height,
    }
}

#[cfg(test)]
mod tests {
    use knockon_client::ClientEvent;
    use knockon_protocol::{PROTOCOL_VERSION, ServerMessage};
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;
    use ratatui::crossterm::event::{KeyCode, KeyEvent};

    use super::*;
    use crate::event::AppEvent;

    fn app(events: impl IntoIterator<Item = AppEvent>) -> App {
        let mut app = App::new("nest-sample".to_owned());
        events.into_iter().for_each(|event| app.handle(event));
        app
    }

    fn screen(app: &App, width: u16, height: u16) -> String {
        let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
        terminal.draw(|frame| draw(frame, app)).unwrap();
        terminal.backend().to_string()
    }

    fn connected() -> AppEvent {
        let (root, version) = ("/work/nest-sample".into(), PROTOCOL_VERSION);
        AppEvent::Daemon(ClientEvent::Connected {
            root,
            pid: 1,
            version,
        })
    }

    fn index(state: IndexState) -> AppEvent {
        AppEvent::Daemon(ClientEvent::Message(ServerMessage::Index { state }))
    }

    #[test]
    fn first_frame_needs_no_daemon() {
        insta::assert_snapshot!(screen(&app([]), 60, 10));
    }

    #[test]
    fn shows_indexing_progress() {
        let app = app([
            connected(),
            index(IndexState::Indexing { done: 3, total: 12 }),
        ]);
        insta::assert_snapshot!(screen(&app, 60, 10));
    }

    #[test]
    fn shows_help_over_a_ready_project() {
        let help = AppEvent::Key(KeyEvent::from(KeyCode::Char('?')));
        let app = app([
            connected(),
            index(IndexState::Ready {
                files: 24,
                millis: 300,
            }),
            help,
        ]);
        insta::assert_snapshot!(screen(&app, 60, 10));
    }

    #[test]
    fn survives_a_tiny_terminal() {
        let help = AppEvent::Key(KeyEvent::from(KeyCode::Char('?')));
        let app = app([help]);
        for (width, height) in [(1, 1), (3, 2), (10, 4)] {
            screen(&app, width, height);
        }
    }

    #[test]
    fn a_lost_daemon_is_shown_and_keys_still_work() {
        let lost = ClientEvent::Disconnected {
            reason: "gone".to_owned(),
        };
        let quit = AppEvent::Key(KeyEvent::from(KeyCode::Char('q')));
        let app = app([connected(), AppEvent::Daemon(lost), quit]);

        assert!(screen(&app, 60, 10).contains("disconnected: gone"));
        assert!(app.should_quit);
    }
}
