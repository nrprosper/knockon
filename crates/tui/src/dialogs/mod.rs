mod refactor;

use knockon_git::{Branch, Change};
use knockon_protocol::{ImpactPage, NewProblem, Query};
use knockon_run::Program;
use ratatui::Frame;
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::layout::Rect;
use ratatui::text::{Line, Span};
use ratatui::widgets::{Clear, Paragraph};

use crate::effect::Effect;
use crate::help::{EVERYWHERE, Keys};
use crate::questions::Topic;
use crate::screens::{Findings, letter};
use crate::text::{count, printable};
use crate::theme::Theme;
use crate::widgets::{Input, fill, row};
use crate::work::Action;

pub use refactor::{MoveDialog, RenameDialog};

const WIDTH: u16 = 64;
const FILES_SHOWN: usize = 12;
const PLACES_SHOWN: usize = 3;
const REASON_LINES: usize = 16;

#[derive(Debug)]
pub enum Dialog {
    Help(Keys),
    Commit {
        message: Input,
        files: usize,
        check: Check,
    },
    NewBranch(Input),
    Rename(RenameDialog),
    Move(MoveDialog),
    Switch {
        branch: Branch,
        changes: Vec<Change>,
    },
    Problem {
        title: &'static str,
        reason: String,
    },
    /// Whether code of this project may run, with what was about to start.
    Run(Vec<Program>),
    /// Programs that are still running.
    Quit(Vec<String>),
    /// Whether the project's own TypeScript may run. Holds its version.
    Trust(String),
}

/// What is known about a commit before it is made.
#[derive(Debug, Default)]
pub enum Check {
    #[default]
    Asking,
    Found(Box<Findings>),
    Failed,
}

impl Check {
    pub fn add(&mut self, page: ImpactPage) {
        if !matches!(self, Self::Found(_)) {
            *self = Self::Found(Box::default());
        }
        if let Self::Found(findings) = self {
            findings.add(page);
        }
    }

    fn lines(&self, width: u16, theme: &Theme) -> Vec<Line<'static>> {
        let one = |text: &str, style| vec![Line::styled(text.to_owned(), style)];
        let findings = match self {
            Self::Found(findings) if findings.breaks() > 0 => findings,
            Self::Found(findings) if findings.is_complete => {
                return one("Breaks nothing", theme.good);
            }
            Self::Asking | Self::Found(_) => return one("Checking what this breaks", theme.muted),
            Self::Failed => return one("Not checked for what it breaks", theme.muted),
        };
        let mut lines = one(&findings.broken().join(", "), theme.bad);
        lines.extend(broken_places(findings).take(PLACES_SHOWN).map(|place| {
            let place = Span::styled(printable(place.as_bytes()), theme.muted);
            row(vec![place], Vec::new(), width)
        }));
        let rest = findings.breaks().saturating_sub(PLACES_SHOWN);
        if rest > 0 {
            let rest = format!("and {rest} more, press 5 to see them");
            lines.push(Line::styled(rest, theme.muted));
        }
        lines
    }
}

fn broken_places(findings: &Findings) -> impl Iterator<Item = String> {
    let problems = findings.problems.iter().map(|NewProblem { problem, .. }| {
        let name = problem.start.file.file_name().unwrap_or_default();
        let message = problem.message.lines().next().unwrap_or_default();
        format!(
            "{}:{}  {message}",
            name.to_string_lossy(),
            problem.start.line
        )
    });
    let missing = findings.missing.iter();
    let missing = missing.map(|missing| format!("{} needs {}", missing.class, missing.needs));
    let lost = findings.lost_routes.iter().map(|lost| {
        let route = format!("{} {}", lost.method, lost.path);
        match lost.guards.as_slice() {
            [] => format!("{route} is gone"),
            guards => format!("{route} loses {}", guards.join(", ")),
        }
    });
    // Few and serious, so errors don't push them out of sight.
    missing.chain(lost).chain(problems)
}

/// What a key press did to a dialog.
#[derive(Debug, PartialEq, Eq)]
pub enum Answer {
    Stay,
    Close,
    Do(Effect),
}

impl Dialog {
    pub fn press(&mut self, key: &KeyEvent) -> Answer {
        if key.code == KeyCode::Esc {
            return Answer::Close;
        }
        match self {
            Self::Help(_) => match key.code {
                KeyCode::Char('?' | 'q') | KeyCode::Enter => Answer::Close,
                _ => Answer::Stay,
            },
            Self::Problem { .. } => match key.code {
                KeyCode::Char('q') | KeyCode::Enter => Answer::Close,
                _ => Answer::Stay,
            },
            // Enter does nothing here, so running code is never allowed by accident.
            Self::Trust(_) => match key.code {
                KeyCode::Char('y') => answer_trust(true),
                KeyCode::Char('n') => answer_trust(false),
                _ => Answer::Stay,
            },
            Self::Run(programs) => match key.code {
                KeyCode::Char('y') => Answer::Do(Effect::TrustAndRun(std::mem::take(programs))),
                KeyCode::Char('n' | 'q') => Answer::Close,
                _ => Answer::Stay,
            },
            Self::Quit(_) => match key.code {
                KeyCode::Char('y') | KeyCode::Enter => Answer::Do(Effect::Quit),
                KeyCode::Char('n' | 'q') => Answer::Close,
                _ => Answer::Stay,
            },
            Self::Commit { message, .. } => {
                let is_control = key.modifiers.contains(KeyModifiers::CONTROL);
                if key.code == KeyCode::Char('o') && is_control {
                    return Answer::Do(Effect::CommitInEditor(message.text()));
                }
                submit(message, key, Action::Commit)
            }
            Self::Rename(dialog) => dialog.press(key),
            Self::Move(dialog) => dialog.press(key),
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
        match self {
            Self::Commit { message: input, .. }
            | Self::NewBranch(input)
            | Self::Rename(RenameDialog { input, .. })
            | Self::Move(MoveDialog { input, .. }) => input.insert(text),
            _ => {}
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
            Self::Help(keys) => {
                let line = |(key, action): &(&'static str, &'static str)| {
                    Line::from(vec![
                        Span::styled(format!("{key:<7}"), theme.strong),
                        Span::styled(*action, theme.muted),
                    ])
                };
                let mut lines: Vec<_> = keys.iter().map(line).collect();
                lines.push(Line::raw(""));
                lines.extend(EVERYWHERE.iter().map(line));
                ("Keys".to_owned(), lines, &[("esc", "close")])
            }
            Self::Commit {
                message,
                files,
                check,
            } => (
                format!("Commit {}", count(*files, "staged file")),
                [
                    vec![typed(message, width), Line::raw("")],
                    check.lines(width, theme),
                ]
                .concat(),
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
            Self::Rename(dialog) => (
                dialog.title(),
                vec![typed(&dialog.input, width)],
                &[("enter", "preview"), ("esc", "cancel")],
            ),
            Self::Move(dialog) => (
                dialog.title(),
                vec![typed(&dialog.input, width)],
                dialog.hints(),
            ),
            Self::Switch { branch, changes } => (
                format!("Switch to {}?", printable(branch.name.as_bytes())),
                preview(changes, width, theme),
                &[("enter", "switch"), ("esc", "cancel")],
            ),
            Self::Trust(version) => (
                format!("Also check with this project's own TypeScript {version}?"),
                TRUST.iter().map(|line| Line::raw(*line)).collect(),
                &[("y", "yes"), ("n", "no"), ("esc", "ask me later")],
            ),
            Self::Run(programs) => {
                let shown = programs.iter().map(|program| &*program.shown);
                let mut lines = some_of(shown, width, theme);
                lines.push(Line::raw(""));
                lines.extend(RUN.iter().map(|line| Line::raw(*line)));
                (
                    "Run code of this project?".to_owned(),
                    lines,
                    &[("y", "yes, run it"), ("n", "no")],
                )
            }
            Self::Quit(titles) => (
                format!("Stop {} and quit?", count(titles.len(), "program")),
                some_of(titles.iter().map(String::as_str), width, theme),
                &[("enter", "stop and quit"), ("esc", "stay")],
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
        let (Self::Commit { message: input, .. }
        | Self::NewBranch(input)
        | Self::Rename(RenameDialog { input, .. })
        | Self::Move(MoveDialog { input, .. })) = self
        else {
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

type Hints = Keys;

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

const RUN: [&str; 5] = [
    "Scripts and tests can do everything that you can, so only",
    "say yes to a project you trust.",
    "",
    "You are asked once per project. A yes also lets its own",
    "TypeScript confirm errors.",
];

const TRUST: [&str; 9] = [
    "knockon finds errors with TypeScript 7, because it is fast.",
    "The project's own version can then confirm them.",
    "",
    "That runs code from this project's node_modules, so only",
    "say yes to a project you trust.",
    "",
    "You are asked once per project. A yes also counts for its",
    "scripts and tests. Press t on this screen to change your",
    "answer.",
];

fn answer_trust(is_allowed: bool) -> Answer {
    Answer::Do(Effect::Ask(Topic::Trust, Query::SetTrust { is_allowed }))
}

/// The first few of a list, and how many more there are.
fn some_of<'a>(
    texts: impl ExactSizeIterator<Item = &'a str>,
    width: u16,
    theme: &Theme,
) -> Vec<Line<'static>> {
    let rest = texts.len().saturating_sub(PLACES_SHOWN);
    let mut lines: Vec<_> = texts
        .take(PLACES_SHOWN)
        .map(|text| {
            let text = Span::styled(printable(text.as_bytes()), theme.strong);
            row(vec![text], Vec::new(), width)
        })
        .collect();
    if rest > 0 {
        lines.push(Line::styled(format!("and {rest} more"), theme.muted));
    }
    lines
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
