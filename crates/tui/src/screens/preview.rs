use std::path::Path;

use knockon_git::Diff;
use knockon_protocol::{ImpactPage, Location, Plan, Query};
use ratatui::Frame;
use ratatui::crossterm::event::{KeyCode, KeyEvent};
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::Style;
use ratatui::text::Span;

use super::{Findings, Focus};
use crate::effect::Effect;
use crate::questions::Topic;
use crate::text::{count, printable, short_path};
use crate::theme::Theme;
use crate::widgets::{Document, List, ListLook, Pane, Step, fill, note, padded, row};

/// What a refactoring would write, and what that would break. Only `y` writes it.
#[derive(Debug)]
pub struct PreviewPage {
    query: Query,
    title: String,
    plan: Option<Plan>,
    pane: Pane,
    findings: Findings,
    /// Why nothing is known about what it breaks.
    unchecked: Option<String>,
    rows: Vec<Row>,
    list: List,
    focus: Focus,
    is_writing: bool,
}

#[derive(Debug)]
struct Row {
    text: String,
    location: Location,
    is_broken: bool,
}

impl PreviewPage {
    pub fn new(title: String, query: Query) -> Self {
        let mut pane = Pane::default();
        pane.title.clone_from(&title);
        Self {
            query,
            title,
            plan: None,
            pane,
            findings: Findings::default(),
            unchecked: None,
            rows: Vec::new(),
            list: List::default(),
            focus: Focus::Detail,
            is_writing: false,
        }
    }

    /// Forgets the plan, because the daemon that made it may be gone, and asks for a new one.
    pub fn restart(&mut self) -> Effect {
        *self = Self::new(self.title.clone(), self.query.clone());
        Effect::Ask(Topic::Plan, self.query.clone())
    }

    pub fn show(&mut self, plan: Plan) {
        self.pane = Pane::default();
        let document = Document::of_diff(Diff::read(plan.patch.clone()));
        self.pane.show(plan.title.clone(), Ok(document));
        self.plan = Some(plan);
        self.arrange();
    }

    pub fn add(&mut self, page: ImpactPage) {
        self.findings.add(page);
        self.arrange();
    }

    pub fn is_writing(&self) -> bool {
        self.is_writing
    }

    pub fn has_plan(&self) -> bool {
        self.plan.is_some()
    }

    pub fn fail_check(&mut self, reason: String) {
        self.unchecked = Some(reason);
    }

    pub fn hints(&self) -> Vec<(&'static str, &'static str)> {
        if !self.has_plan() || self.is_writing {
            return vec![("esc", "back")];
        }
        let mut hints = vec![("y", "write it"), ("esc", "back")];
        if self.is_list_focused() {
            hints.extend([("e", "edit"), ("tab", "changes")]);
        } else {
            hints.push(("n", "next change"));
            if !self.rows.is_empty() {
                hints.push(("tab", "what needs a look"));
            }
        }
        hints
    }

    fn is_list_focused(&self) -> bool {
        self.focus == Focus::List
    }

    /// Returns `None` when the page should close.
    pub fn press(&mut self, key: &KeyEvent) -> Option<Vec<Effect>> {
        let Some(plan) = self.plan.as_ref().filter(|_| !self.is_writing) else {
            // Files that are being written can't be called back.
            return (self.is_writing || key.code != KeyCode::Esc).then(Vec::new);
        };
        let is_plain = key.modifiers.is_empty();
        match key.code {
            KeyCode::Esc => return None,
            KeyCode::Char('y') if is_plain => {
                self.is_writing = true;
                let query = Query::Apply { plan: plan.id };
                return Some(vec![Effect::Ask(Topic::Apply, query)]);
            }
            KeyCode::Tab | KeyCode::BackTab if !self.rows.is_empty() => {
                self.focus = match self.focus {
                    Focus::List => Focus::Detail,
                    Focus::Detail => Focus::List,
                };
            }
            KeyCode::Char('e') if self.is_list_focused() => {
                let at = self.rows.get(self.list.selected).map(|row| &row.location);
                let edit = at.map(|at| Effect::Edit {
                    file: at.file.clone(),
                    line: at.line,
                });
                return Some(edit.into_iter().collect());
            }
            _ if self.is_list_focused() => {
                if let Some(step) = Step::from_key(key) {
                    self.list.step(step, self.rows.len());
                }
            }
            _ => self.pane.press(key),
        }
        Some(Vec::new())
    }

    // What breaks comes before what the edits left alone.
    fn arrange(&mut self) {
        let found = &self.findings;
        let broken = |text: String, location: &Location| Row {
            text,
            location: location.clone(),
            is_broken: true,
        };
        let missing = found.missing.iter().map(|missing| {
            let text = format!(
                "{} needs {}, which {} doesn't have",
                missing.class, missing.needs, missing.module
            );
            broken(text, &missing.location)
        });
        let lost = found.lost_routes.iter().map(|lost| {
            let route = format!("{} {}", lost.method, lost.path);
            let text = match lost.guards.as_slice() {
                [] => format!("{route} is gone"),
                guards => format!("{route} loses {}", guards.join(", ")),
            };
            broken(text, &lost.location)
        });
        let problems = found.problems.iter().map(|found| {
            let text = found.problem.message.lines().next().unwrap_or_default();
            broken(text.to_owned(), &found.problem.start)
        });
        let notes = self.plan.iter().flat_map(|plan| &plan.notes);
        let notes = notes.map(|note| Row {
            text: note.text.clone(),
            location: note.location.clone(),
            is_broken: false,
        });
        self.rows = missing.chain(lost).chain(problems).chain(notes).collect();
        self.list.clamp(self.rows.len());
    }

    fn verdict(&self) -> (String, fn(&Theme) -> Style) {
        let notes = self.rows.iter().filter(|row| !row.is_broken).count();
        let and_notes = match notes {
            0 => String::new(),
            notes => format!(", {} to look at yourself", count(notes, "place")),
        };
        if self.is_writing {
            return ("Writing".to_owned(), |theme| theme.muted);
        }
        if self.findings.breaks() > 0 {
            let broken = self.findings.broken().join(", ");
            return (format!("{broken}{and_notes}"), |theme| theme.bad);
        }
        if let Some(reason) = &self.unchecked {
            let text = format!("Not checked for what it breaks: {reason}");
            return (text, |theme| theme.warn);
        }
        if !self.findings.is_complete {
            return ("Checking what this breaks".to_owned(), |theme| theme.muted);
        }
        let style: fn(&Theme) -> Style = match notes {
            0 => |theme| theme.good,
            _ => |theme| theme.warn,
        };
        (format!("Breaks nothing{and_notes}"), style)
    }

    pub fn draw(&mut self, frame: &mut Frame, area: Rect, root: &Path, theme: &Theme) {
        let shown = u16::try_from(self.rows.len()).unwrap_or(u16::MAX);
        let panel = 1 + shown.min(area.height / 3);
        let [body, panel] =
            Layout::vertical([Constraint::Min(0), Constraint::Length(panel)]).areas(area);
        self.pane.draw(frame, body, !self.is_list_focused(), theme);
        fill(frame, panel, theme.side);
        if self.plan.is_none() {
            return note(frame, padded(panel), "Working out the edits", theme);
        }
        let [summary, places] =
            Layout::vertical([Constraint::Length(1), Constraint::Min(0)]).areas(panel);
        let (text, style) = self.verdict();
        let text = Span::styled(printable(text.as_bytes()), style(theme));
        let files = self.plan.as_ref().map_or(0, |plan| plan.files as usize);
        let right = Span::styled(count(files, "file"), theme.muted);
        let summary = padded(summary);
        frame.render_widget(row(vec![text], vec![right], summary.width), summary);
        let look = ListLook {
            selected: if self.is_list_focused() {
                theme.selected
            } else {
                Style::new()
            },
            scroll: theme.faint,
        };
        let rows = &self.rows;
        self.list
            .draw(frame, places, rows.len(), look, |index, width| {
                let Row {
                    text,
                    location,
                    is_broken,
                } = &rows[index];
                let mark = if *is_broken { theme.bad } else { theme.warn };
                let left = vec![
                    Span::styled(" ▪ ", mark),
                    Span::raw(printable(text.as_bytes())),
                ];
                let place = format!("{}:{} ", short_path(root, &location.file), location.line);
                row(left, vec![Span::styled(place, theme.muted)], width)
            });
    }
}
