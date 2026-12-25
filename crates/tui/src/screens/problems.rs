use std::collections::HashSet;
use std::path::{Path, PathBuf};

use knockon_protocol::{Confirmation, Location, Problem, ProblemsPage, Query};
use ratatui::Frame;
use ratatui::crossterm::event::{KeyCode, KeyEvent};
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::text::{Line, Span, Text};
use ratatui::widgets::{Paragraph, Wrap};

use super::places::file_row;
use super::{Focus, halves};
use crate::code::Source;
use crate::effect::Effect;
use crate::questions::Topic;
use crate::text::{count, printable};
use crate::theme::Theme;
use crate::widgets::{List, ListLook, Step, Viewer, fill, note, padded, row};

const MESSAGE_LINES: u16 = 6;

/// Errors in the changed files, or in the whole project when asked.
#[derive(Debug, Default)]
pub struct Problems {
    scope: Scope,
    /// The changed files of the project, as full paths.
    changed: Vec<PathBuf>,
    found: Vec<Problem>,
    incoming: Vec<Problem>,
    /// How many parts are checked, out of how many. Nothing while it isn't running.
    progress: Option<(u32, u32)>,
    is_checked: bool,
    /// Files changed after the whole project was checked.
    is_outdated: bool,
    second_opinion: SecondOpinion,
    items: Vec<Item>,
    rows: Vec<Row>,
    list: List,
    preview: Viewer,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Scope {
    #[default]
    Changed,
    Everything,
}

/// What the project's own TypeScript says.
#[derive(Debug, Default)]
enum SecondOpinion {
    /// It isn't known whether it may run.
    #[default]
    Unknown,
    /// The project uses the same engine as knockon.
    Same,
    /// The user hasn't answered yet, or said no.
    NotAllowed(String),
    Wanted(String),
    Running(String),
    Given(Confirmation),
}

#[derive(Clone, Debug)]
struct Item {
    problem: Problem,
    agreement: Agreement,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Agreement {
    /// Both say so, or only one was asked.
    Fine,
    OnlyEngine,
    OnlyProject,
}

#[derive(Clone, Copy, Debug)]
enum Row {
    File(usize),
    Problem(usize),
}

impl Problems {
    /// Checks the changed files again. The errors on screen stay until the answer is here.
    pub fn update_changed(&mut self, changed: Vec<PathBuf>) -> Vec<Effect> {
        self.changed = changed;
        match self.scope {
            Scope::Changed => self.check_changed(),
            Scope::Everything => Vec::new(),
        }
    }

    /// Something in the project was edited, so older answers may be wrong.
    pub fn expire(&mut self) {
        self.is_outdated = self.scope == Scope::Everything;
        if let SecondOpinion::Given(confirmation) = &self.second_opinion {
            self.second_opinion = SecondOpinion::Wanted(confirmation.typescript.clone());
        } else if let SecondOpinion::Running(version) = &self.second_opinion {
            self.second_opinion = SecondOpinion::Wanted(version.clone());
        }
    }

    fn check_changed(&mut self) -> Vec<Effect> {
        self.incoming.clear();
        let files = self.changed.clone();
        self.progress = Some((0, u32::try_from(files.len()).unwrap_or(u32::MAX)));
        vec![Effect::Ask(Topic::Problems, Query::Problems { files })]
    }

    /// What the screen needs when it opens.
    pub fn open(&mut self) -> Vec<Effect> {
        let mut effects = self.confirm();
        if matches!(self.second_opinion, SecondOpinion::Unknown) {
            effects.push(Effect::Ask(Topic::Trust, Query::Trust));
        }
        effects.extend(self.preview.reload());
        effects
    }

    pub fn press(&mut self, key: &KeyEvent) -> Vec<Effect> {
        let place = self.selected().map(|item| item.problem.start.clone());
        match (key.code, place) {
            (KeyCode::Char('a'), _) => return self.switch_scope(),
            (KeyCode::Char('t'), _) => {
                return match &self.second_opinion {
                    SecondOpinion::Same => Vec::new(),
                    SecondOpinion::Unknown => vec![Effect::Ask(Topic::Trust, Query::Trust)],
                    SecondOpinion::NotAllowed(version)
                    | SecondOpinion::Wanted(version)
                    | SecondOpinion::Running(version) => vec![Effect::AskTrust(version.clone())],
                    SecondOpinion::Given(confirmation) => {
                        vec![Effect::AskTrust(confirmation.typescript.clone())]
                    }
                };
            }
            (KeyCode::Enter, Some(place)) => return vec![Effect::Open(place)],
            (KeyCode::Char('e'), Some(Location { file, line, .. })) => {
                return vec![Effect::Edit { file, line }];
            }
            _ => {}
        }
        if let Some(step) = Step::from_key(key) {
            let before = self.list.selected;
            self.list.step(step, self.rows.len());
            self.leave_heading(self.list.selected < before);
            return self.look();
        }
        Vec::new()
    }

    fn switch_scope(&mut self) -> Vec<Effect> {
        if self.scope == Scope::Everything && !self.is_outdated {
            self.scope = Scope::Changed;
            self.is_checked = false;
            self.found.clear();
            let _ = self.arrange();
            return self.check_changed();
        }
        self.scope = Scope::Everything;
        self.is_checked = false;
        self.is_outdated = false;
        self.incoming.clear();
        self.found.clear();
        self.progress = Some((0, 0));
        let _ = self.arrange();
        vec![Effect::Ask(Topic::Problems, Query::AllProblems)]
    }

    pub fn add(&mut self, page: ProblemsPage) -> Vec<Effect> {
        self.incoming.extend(page.problems);
        self.progress = (!page.last).then_some((page.checked, page.total));
        // A first check shows what it has so far. A later one replaces everything at once.
        if page.last {
            self.found = std::mem::take(&mut self.incoming);
            self.is_checked = true;
        } else if self.is_checked {
            return Vec::new();
        } else {
            self.found.clone_from(&self.incoming);
        }
        self.found.sort_unstable();
        self.arrange()
    }

    pub fn restart(&mut self) {
        self.incoming.clear();
    }

    pub fn stop(&mut self) {
        self.progress = None;
    }

    pub fn set_trust(&mut self, typescript: Option<String>, is_allowed: Option<bool>) {
        self.second_opinion = match (typescript, is_allowed) {
            (None, _) => SecondOpinion::Same,
            (Some(version), Some(true)) => SecondOpinion::Wanted(version),
            (Some(version), _) => SecondOpinion::NotAllowed(version),
        };
        let _ = self.arrange();
    }

    /// Asks the project's own TypeScript, once the engine has answered.
    pub fn confirm(&mut self) -> Vec<Effect> {
        let SecondOpinion::Wanted(version) = &self.second_opinion else {
            return Vec::new();
        };
        if self.progress.is_some() || self.changed.is_empty() {
            return Vec::new();
        }
        self.second_opinion = SecondOpinion::Running(version.clone());
        let files = self.changed.clone();
        vec![Effect::Ask(Topic::Confirm, Query::Confirm { files })]
    }

    pub fn show_confirmation(&mut self, mut confirmation: Confirmation) -> Vec<Effect> {
        // An answer about older files is worth nothing.
        let SecondOpinion::Running(version) = &self.second_opinion else {
            return Vec::new();
        };
        // No file belonged to a project, so there was nothing to run.
        if confirmation.typescript.is_empty() {
            confirmation.typescript.clone_from(version);
        }
        self.second_opinion = SecondOpinion::Given(confirmation);
        self.arrange()
    }

    /// The errors in changed files, for the number beside the screen's name.
    pub fn count(&self) -> usize {
        self.items.len()
    }

    pub fn show_source(&mut self, file: &Path, source: &mut Option<Result<Source, String>>) {
        self.preview.show(file, source);
    }

    // TypeScript 7 numbers some errors differently, so only places are compared.
    fn compare(&self) -> Vec<Item> {
        let place = |problem: &Problem| (problem.start.file.clone(), problem.start.line);
        let SecondOpinion::Given(theirs) = &self.second_opinion else {
            return self.found.iter().map(Item::fine).collect();
        };
        let checked: HashSet<_> = theirs.files.iter().collect();
        let their_places: HashSet<_> = theirs.problems.iter().map(place).collect();
        let our_places: HashSet<_> = self.found.iter().map(place).collect();
        let mut items: Vec<_> = self
            .found
            .iter()
            .map(|problem| {
                let is_missing = checked.contains(&problem.start.file)
                    && !their_places.contains(&place(problem));
                Item {
                    problem: problem.clone(),
                    agreement: if is_missing {
                        Agreement::OnlyEngine
                    } else {
                        Agreement::Fine
                    },
                }
            })
            .collect();
        let missed = theirs
            .problems
            .iter()
            .filter(|problem| !our_places.contains(&place(problem)));
        items.extend(missed.map(|problem| Item {
            problem: problem.clone(),
            agreement: Agreement::OnlyProject,
        }));
        items.sort_by(|one, other| one.problem.cmp(&other.problem));
        items
    }

    fn arrange(&mut self) -> Vec<Effect> {
        let selected = self.selected().map(|item| item.problem.clone());
        self.items = self.compare();
        self.rows.clear();
        for (index, item) in self.items.iter().enumerate() {
            let file = &item.problem.start.file;
            if index == 0 || self.items[index - 1].problem.start.file != *file {
                self.rows.push(Row::File(index));
            }
            self.rows.push(Row::Problem(index));
        }
        let same = selected.and_then(|problem| {
            let is_same =
                |row: &Row| matches!(row, Row::Problem(at) if self.items[*at].problem == problem);
            self.rows.iter().position(is_same)
        });
        self.list.selected = same.unwrap_or(self.list.selected);
        self.list.clamp(self.rows.len());
        self.leave_heading(false);
        self.look()
    }

    fn leave_heading(&mut self, is_going_up: bool) {
        if !matches!(self.rows.get(self.list.selected), Some(Row::File(_))) {
            return;
        }
        if is_going_up && self.list.selected > 0 {
            self.list.selected -= 1;
        } else {
            self.list.selected += 1;
        }
    }

    fn selected(&self) -> Option<&Item> {
        match self.rows.get(self.list.selected)? {
            Row::Problem(index) => self.items.get(*index),
            Row::File(_) => None,
        }
    }

    fn look(&mut self) -> Vec<Effect> {
        let Some(item) = self.selected() else {
            self.preview.clear();
            return Vec::new();
        };
        let problem = item.problem.clone();
        let end = (problem.end_line, problem.end_column);
        self.preview.open(&problem.start, Some(end))
    }

    pub fn hints(&self) -> Vec<(&'static str, &'static str)> {
        let all = match (self.scope, self.is_outdated) {
            (Scope::Changed, _) => "check everything",
            (Scope::Everything, true) => "check again",
            (Scope::Everything, false) => "only my changes",
        };
        let mut hints = vec![("a", all)];
        if !self.items.is_empty() {
            hints.extend([("enter", "open code"), ("e", "edit")]);
        }
        if !matches!(self.second_opinion, SecondOpinion::Same) {
            hints.push(("t", "own TypeScript"));
        }
        hints
    }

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
        let [side, main] = halves(body, 45, Focus::List);
        fill(frame, title, theme.bar);
        fill(frame, side, theme.side);
        fill(frame, main, theme.base);
        let title = padded(title);
        let (left, right) = (self.summary(is_loading, theme), self.opinion(theme));
        frame.render_widget(row(left, right, title.width), title);
        if self.rows.is_empty() {
            let text = self.empty_reason(is_loading);
            return note(frame, padded(side), text, theme);
        }
        self.draw_list(frame, side, root, theme);
        if main.width > 0 {
            self.draw_detail(frame, main, theme);
        }
    }

    fn summary(&self, is_loading: bool, theme: &Theme) -> Vec<Span<'static>> {
        let place = match self.scope {
            Scope::Changed => count(self.changed.len(), "changed file"),
            Scope::Everything => "the whole project".to_owned(),
        };
        let mut spans = Vec::new();
        if self.is_checked || !self.items.is_empty() {
            let errors = count(self.items.len(), "error");
            let style = if self.items.is_empty() {
                theme.good
            } else {
                theme.bad
            };
            spans.push(Span::styled(errors, style));
            spans.push(Span::styled(format!(" in {place}"), theme.muted));
        } else {
            spans.push(Span::styled(place, theme.muted));
        }
        match self.progress {
            Some((done, total)) if total > 0 && !is_loading => {
                let text = format!("  checked {done} of {total}");
                spans.push(Span::styled(text, theme.warn));
            }
            Some(_) if !is_loading => spans.push(Span::styled("  checking", theme.warn)),
            _ if self.is_outdated => {
                spans.push(Span::styled("  files changed since", theme.warn));
            }
            _ => {}
        }
        spans
    }

    fn opinion(&self, theme: &Theme) -> Vec<Span<'static>> {
        let (text, style) = match &self.second_opinion {
            SecondOpinion::Unknown | SecondOpinion::Same => return Vec::new(),
            SecondOpinion::NotAllowed(version) => {
                (format!("not checked with {version}"), theme.muted)
            }
            SecondOpinion::Wanted(version) => {
                (format!("TypeScript {version} is next"), theme.muted)
            }
            SecondOpinion::Running(version) => (format!("asking TypeScript {version}"), theme.warn),
            SecondOpinion::Given(confirmation) => {
                let version = &confirmation.typescript;
                let differs = |item: &&Item| item.agreement != Agreement::Fine;
                match (
                    &confirmation.reason,
                    self.items.iter().filter(differs).count(),
                ) {
                    (Some(reason), _) => {
                        (format!("{version} can't check this: {reason}"), theme.warn)
                    }
                    (None, 0) if self.scope == Scope::Everything => {
                        let text = format!("TypeScript {version} agrees on your changes");
                        (text, theme.good)
                    }
                    (None, 0) => (format!("TypeScript {version} agrees"), theme.good),
                    (None, differences) => {
                        let differences = count(differences, "difference");
                        (format!("{differences} with {version}"), theme.warn)
                    }
                }
            }
        };
        vec![Span::styled(printable(text.as_bytes()), style)]
    }

    fn empty_reason(&self, is_loading: bool) -> &'static str {
        match self.scope {
            _ if is_loading => "Waiting for the project to load",
            Scope::Changed if self.changed.is_empty() => {
                "Nothing has changed. Press a to check the whole project."
            }
            _ if !self.is_checked => "Checking",
            Scope::Changed => "Your changes have no errors",
            Scope::Everything => "The project has no errors",
        }
    }

    fn draw_list(&mut self, frame: &mut Frame, area: Rect, root: &Path, theme: &Theme) {
        let look = ListLook::new(theme, true);
        let (rows, items) = (&self.rows, &self.items);
        let version = match &self.second_opinion {
            SecondOpinion::Given(confirmation) => confirmation.typescript.as_str(),
            _ => "",
        };
        self.list
            .draw(frame, area, rows.len(), look, |index, width| {
                match rows[index] {
                    Row::File(first) => {
                        let file = &items[first].problem.start.file;
                        let same = |item: &&Item| item.problem.start.file == *file;
                        let in_file = items[first..].iter().take_while(same).count();
                        file_row(root, file, in_file, width, theme)
                    }
                    Row::Problem(index) => {
                        let Item { problem, agreement } = &items[index];
                        let message = problem.message.lines().next().unwrap_or_default();
                        let left = vec![
                            Span::styled(format!("{:>6}  ", problem.start.line), theme.faint),
                            Span::raw(printable(message.as_bytes())),
                        ];
                        let right = match agreement {
                            Agreement::Fine => Vec::new(),
                            Agreement::OnlyEngine => {
                                vec![Span::styled(format!("not in {version}"), theme.warn)]
                            }
                            Agreement::OnlyProject => {
                                vec![Span::styled(format!("only in {version}"), theme.warn)]
                            }
                        };
                        row(left, right, width)
                    }
                }
            });
    }

    fn draw_detail(&mut self, frame: &mut Frame, area: Rect, theme: &Theme) {
        let Some(problem) = self.selected().map(|item| &item.problem) else {
            return;
        };
        let mut lines: Vec<_> = problem
            .message
            .lines()
            .map(|line| Line::raw(printable(line.as_bytes())))
            .collect();
        if let Some(first) = lines.first_mut() {
            first.style = theme.bad;
            let code = format!("TS{}  ", problem.code);
            first.spans.insert(0, Span::styled(code, theme.muted));
        }
        let message = Paragraph::new(Text::from(lines)).wrap(Wrap { trim: false });
        let inside = padded(area);
        let height = wrapped_height(&problem.message, inside.width).min(MESSAGE_LINES);
        let [top, _, body] = Layout::vertical([
            Constraint::Length(height),
            Constraint::Length(1),
            Constraint::Min(0),
        ])
        .areas(area);
        frame.render_widget(message, padded(top));
        self.preview.draw(frame, body, false, theme);
    }
}

impl Item {
    fn fine(problem: &Problem) -> Self {
        Self {
            problem: problem.clone(),
            agreement: Agreement::Fine,
        }
    }
}

// Words wrap a little earlier than letters would, so one line is added for long texts.
fn wrapped_height(text: &str, width: u16) -> u16 {
    let width = usize::from(width).max(1);
    let lines = text.lines().enumerate().map(|(index, line)| {
        let code = if index == 0 { "TS2322  ".len() } else { 0 };
        let length = Span::raw(line).width() + code;
        let lines = length.div_ceil(width).max(1);
        lines + usize::from(lines > 1)
    });
    u16::try_from(lines.sum::<usize>()).unwrap_or(u16::MAX)
}
