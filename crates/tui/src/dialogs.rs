use knockon_git::{Branch, Change};
use ratatui::Frame;
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::layout::Rect;
use ratatui::text::{Line, Span};
use ratatui::widgets::{Clear, Paragraph};

use crate::effect::Effect;
use crate::git::Action;
use crate::screens::letter;
use crate::text::{count, printable};
use crate::theme::Theme;
use crate::widgets::{Input, fill, row};

const WIDTH: u16 = 64;
const FILES_SHOWN: usize = 12;
const REASON_LINES: usize = 16;

#[derive(Debug)]
pub enum Dialog {
    Help,
    Commit {
        message: Input,
        files: usize,
    },
    NewBranch(Input),
    Switch {
        branch: Branch,
        changes: Vec<Change>,
    },
    Problem {
        title: &'static str,
        reason: String,
    },
}

/// What a key press did to a dialog.
#[derive(Debug, PartialEq, Eq)]
pub enum Answer {
    Stay,
    Close,
    Do(Effect),
}

const KEYS: [(&str, &str); 15] = [
    ("1 2 3", "changes, history, branches"),
    ("j k", "move, also with the arrow keys"),
    ("g G", "first and last"),
    ("tab", "between the list and the diff"),
    ("n p", "next and previous change in a diff"),
    ("H L", "scroll a diff sideways"),
    ("space", "stage or unstage a file, section or hunk"),
    ("a u", "stage all, unstage all"),
    ("c", "commit what is staged"),
    ("C", "write the message in your editor"),
    ("e", "open the file in your editor"),
    ("b", "who changed each line"),
    ("enter", "switch branch, open a commit"),
    ("N", "new branch, from the branches screen"),
    ("r q", "refresh, quit"),
];

impl Dialog {
    pub fn press(&mut self, key: &KeyEvent) -> Answer {
        if key.code == KeyCode::Esc {
            return Answer::Close;
        }
        match self {
            Self::Help => match key.code {
                KeyCode::Char('?' | 'q') | KeyCode::Enter => Answer::Close,
                _ => Answer::Stay,
            },
            Self::Problem { .. } => match key.code {
                KeyCode::Char('q') | KeyCode::Enter => Answer::Close,
                _ => Answer::Stay,
            },
            Self::Commit { message, .. } => {
                let is_control = key.modifiers.contains(KeyModifiers::CONTROL);
                if key.code == KeyCode::Char('o') && is_control {
                    return Answer::Do(Effect::CommitInEditor(message.text()));
                }
                submit(message, key, Action::Commit)
            }
            Self::NewBranch(name) => submit(name, key, Action::CreateBranch),
            Self::Switch { branch, .. } => match key.code {
                KeyCode::Enter | KeyCode::Char('y') => {
                    Answer::Do(Effect::Act(Action::Switch(branch.clone())))
                }
                KeyCode::Char('n' | 'q') => Answer::Close,
                _ => Answer::Stay,
            },
        }
    }

    pub fn paste(&mut self, text: &str) {
        if let Self::Commit { message: input, .. } | Self::NewBranch(input) = self {
            input.insert(text);
        }
    }

    pub fn draw(&self, frame: &mut Frame, area: Rect, theme: &Theme) {
        let width = WIDTH.min(area.width);
        let inner = width.saturating_sub(5);
        let (title, lines, hint) = self.content(inner, theme);
        let height = u16::try_from(lines.len()).unwrap_or(u16::MAX);
        let height = height.saturating_add(6).min(area.height);
        let area = Rect {
            x: area.x + (area.width - width) / 2,
            // A little above the middle looks centred.
            y: area.y + (area.height - height) / 3,
            width,
            height,
        };
        frame.render_widget(Clear, area);
        fill(frame, area, theme.dialog);
        for y in area.y..area.bottom() {
            if area.width > 0 {
                frame.buffer_mut()[(area.x, y)]
                    .set_symbol("▎")
                    .set_style(theme.accent);
            }
        }
        let mut text = vec![
            Line::raw(""),
            Line::styled(title, theme.strong),
            Line::raw(""),
        ];
        text.extend(lines);
        text.push(Line::raw(""));
        text.push(hints(hint, theme));
        let inside = Rect {
            x: area.x + 3.min(area.width),
            width: inner,
            ..area
        };
        frame.render_widget(Paragraph::new(text), inside);
        self.draw_cursor(frame, inside);
    }

    fn content(&self, width: u16, theme: &Theme) -> (String, Vec<Line<'_>>, Hints) {
        match self {
            Self::Help => {
                let line = |(key, action): &(&'static str, &'static str)| {
                    Line::from(vec![
                        Span::styled(format!("{key:<7}"), theme.strong),
                        Span::styled(*action, theme.muted),
                    ])
                };
                let lines = KEYS.iter().map(line).collect();
                ("Keys".to_owned(), lines, &[("esc", "close")])
            }
            Self::Commit { message, files } => (
                format!("Commit {}", count(*files, "staged file")),
                vec![typed(message, width)],
                &[
                    ("enter", "commit"),
                    ("ctrl+o", "write in editor"),
                    ("esc", "cancel"),
                ],
            ),
            Self::NewBranch(name) => (
                "New branch from the current commit".to_owned(),
                vec![typed(name, width)],
                &[("enter", "create and switch"), ("esc", "cancel")],
            ),
            Self::Switch { branch, changes } => (
                format!("Switch to {}?", printable(branch.name.as_bytes())),
                preview(changes, width, theme),
                &[("enter", "switch"), ("esc", "cancel")],
            ),
            Self::Problem { title, reason } => {
                let lines: Vec<_> = reason.lines().collect();
                // The end of a hook's output is where the errors are.
                let end = &lines[lines.len().saturating_sub(REASON_LINES)..];
                let lines = end.iter().map(|line| Line::raw(printable(line.as_bytes())));
                ((*title).to_owned(), lines.collect(), &[("esc", "close")])
            }
        }
    }

    fn draw_cursor(&self, frame: &mut Frame, inside: Rect) {
        let (Self::Commit { message: input, .. } | Self::NewBranch(input)) = self else {
            return;
        };
        let column = Span::raw(input.before_cursor()).width();
        let shown = column.min(usize::from(inside.width.saturating_sub(1)));
        let y = inside.y + 3;
        if y < inside.bottom() {
            let x = inside.x + u16::try_from(shown).unwrap_or(0);
            frame.set_cursor_position((x, y));
        }
    }
}

type Hints = &'static [(&'static str, &'static str)];

/// Keys are bright and what they do is dim, so the keys can be found quickly.
pub fn hints<'a>(hints: &[(&'a str, &'a str)], theme: &Theme) -> Line<'a> {
    let spans = hints.iter().enumerate().flat_map(|(index, (key, action))| {
        let gap = if index > 0 { "   " } else { "" };
        [
            Span::styled(format!("{gap}{key} "), theme.strong),
            Span::styled(*action, theme.muted),
        ]
    });
    Line::from_iter(spans)
}

fn submit(input: &mut Input, key: &KeyEvent, action: fn(String) -> Action) -> Answer {
    if key.code != KeyCode::Enter {
        input.press(key);
        return Answer::Stay;
    }
    let text = input.text().trim().to_owned();
    if text.is_empty() {
        return Answer::Stay;
    }
    Answer::Do(Effect::Act(action(text)))
}

// Long text scrolls so that the cursor stays visible.
fn typed(input: &Input, width: u16) -> Line<'static> {
    let hidden = Span::raw(input.before_cursor())
        .width()
        .saturating_sub(usize::from(width.saturating_sub(1)));
    Line::raw(input.text().chars().skip(hidden).collect::<String>())
}

fn preview(changes: &[Change], width: u16, theme: &Theme) -> Vec<Line<'static>> {
    if changes.is_empty() {
        return vec![Line::styled("No file will change.", theme.muted)];
    }
    let title = format!("{} will change on disk:", count(changes.len(), "file"));
    let mut lines = vec![Line::styled(title, theme.muted)];
    lines.extend(changes.iter().take(FILES_SHOWN).map(|change| {
        let (letter, style) = change
            .unstaged
            .map_or(("", theme.muted), |kind| letter(kind, theme));
        let name = printable(change.path.as_os_str().as_encoded_bytes());
        row(vec![name.into()], vec![Span::styled(letter, style)], width)
    }));
    if changes.len() > FILES_SHOWN {
        let rest = format!("and {} more", changes.len() - FILES_SHOWN);
        lines.push(Line::styled(rest, theme.muted));
    }
    lines
}
