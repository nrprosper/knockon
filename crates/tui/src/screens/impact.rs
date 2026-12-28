use std::path::{Path, PathBuf};

use knockon_git::Kind;
use knockon_protocol::{EditKind, ImpactPage, ImpactScope, Location, Query};
use knockon_run::Test;
use ratatui::Frame;
use ratatui::crossterm::event::{KeyCode, KeyEvent};
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::Style;
use ratatui::text::{Line, Span};

use super::findings::{Findings, Tally};
use super::{Focus, halves, letter};
use crate::effect::Effect;
use crate::questions::Topic;
use crate::text::{count, printable, short_name};
use crate::theme::Theme;
use crate::widgets::{List, ListLook, Step, fill, note, padded, row};
use crate::work::Look;

/// What the edits reach: the code that breaks, the code that uses them and the tests.
#[derive(Debug)]
pub struct Impact {
    pub focus: Focus,
    scope: ImpactScope,
    found: Findings,
    incoming: Findings,
    is_running: bool,
    /// Files changed since the last question.
    is_outdated: bool,
    failure: Option<String>,
    /// For all changes together, then for each of them.
    tallies: Vec<Tally>,
    changes: List,
    details: List,
    rows: Vec<Row>,
    places: Vec<(PathBuf, u32)>,
    lines: Vec<String>,
}

/// One line about the selected change.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Row {
    Heading(&'static str, usize),
    Problem(usize),
    Missing(usize),
    LostRoute(usize),
    Route(usize),
    /// Holds its place in the list of lines as well.
    Usage(usize, usize),
    Test(usize),
    Gap,
}

impl Default for Impact {
    fn default() -> Self {
        Self {
            focus: Focus::List,
            scope: ImpactScope::Uncommitted,
            found: Findings::default(),
            incoming: Findings::default(),
            is_running: false,
            is_outdated: true,
            failure: None,
            tallies: Vec::new(),
            changes: List::default(),
            details: List::default(),
            rows: Vec::new(),
            places: Vec::new(),
            lines: Vec::new(),
        }
    }
}

impl Impact {
    pub fn expire(&mut self) {
        self.is_outdated = true;
    }

    /// Asks again after an edit. What is on screen stays until the new answer is complete.
    pub fn update(&mut self) -> Vec<Effect> {
        if !self.is_outdated {
            return Vec::new();
        }
        self.is_outdated = false;
        self.is_running = true;
        self.failure = None;
        self.incoming = Findings::default();
        let scope = self.scope;
        vec![Effect::Ask(Topic::Impact, Query::Impact { scope })]
    }

    pub fn restart(&mut self) {
        self.incoming = Findings::default();
    }

    pub fn fail(&mut self, reason: String) {
        self.is_running = false;
        self.failure = Some(reason);
    }

    pub fn add(&mut self, page: ImpactPage) -> Vec<Effect> {
        let is_last = page.last;
        self.incoming.add(page);
        self.is_running = !is_last;
        if is_last {
            self.found = std::mem::take(&mut self.incoming);
        } else if self.found.is_complete {
            return Vec::new();
        } else {
            self.found.clone_from(&self.incoming);
        }
        let all = self.found.changes.iter().map(|change| Some(change.id));
        let all = std::iter::once(None).chain(all);
        self.tallies = all.map(|change| self.found.tally(change)).collect();
        self.changes.clamp(self.length());
        self.arrange()
    }

    /// How many places broke, for the number beside the screen's name.
    pub fn count(&self) -> usize {
        self.found.breaks()
    }

    // The first row stands for all changes together.
    fn length(&self) -> usize {
        self.found.changes.len() + usize::from(!self.found.is_empty())
    }

    fn selected(&self) -> Option<u32> {
        let index = self.changes.selected.checked_sub(1)?;
        self.found.changes.get(index).map(|change| change.id)
    }

    fn arrange(&mut self) -> Vec<Effect> {
        let of = self.selected();
        self.rows.clear();
        let mut section = |title, rows: Vec<Row>| {
            if rows.is_empty() {
                return;
            }
            if !self.rows.is_empty() {
                self.rows.push(Row::Gap);
            }
            self.rows.push(Row::Heading(title, rows.len()));
            self.rows.extend(rows);
        };
        section(
            "Breaks",
            self.found.problems_of(of).map(Row::Problem).collect(),
        );
        if of.is_none() {
            let missing = 0..self.found.missing.len();
            section(
                "Nest can't start without",
                missing.map(Row::Missing).collect(),
            );
            let lost = self.found.lost_routes.iter().enumerate();
            let (gone, open): (Vec<_>, Vec<_>) = lost.partition(|(_, lost)| lost.guards.is_empty());
            let rows = |lost: Vec<(usize, _)>| {
                let lost = lost.into_iter().map(|(index, _)| index);
                lost.map(Row::LostRoute).collect()
            };
            section("Routes that are gone", rows(gone));
            section("Routes that lost a guard", rows(open));
        }
        section(
            "Routes that run it",
            self.found.routes_of(of).map(Row::Route).collect(),
        );
        section(
            "Tests that run it",
            self.found.tests_of(of).map(Row::Test).collect(),
        );
        let usages: Vec<_> = self.found.usages_of(of).collect();
        let places = usages.iter().map(|index| {
            let place = &self.found.usages[*index].location;
            (place.file.clone(), place.line)
        });
        let places: Vec<_> = places.collect();
        let usages = (0..)
            .zip(usages)
            .map(|(line, usage)| Row::Usage(usage, line));
        section("Used by", usages.collect());
        self.details.clamp(self.rows.len());
        self.leave_heading(false);
        if places == self.places {
            return Vec::new();
        }
        self.places.clone_from(&places);
        self.lines.clear();
        vec![Effect::Look(Look::Lines(places))]
    }

    pub fn show_lines(&mut self, places: &[(PathBuf, u32)], lines: Vec<String>) {
        if places == self.places {
            self.lines = lines;
        }
    }

    fn leave_heading(&mut self, is_going_up: bool) {
        let rows = &self.rows;
        let is_title = |index: usize| matches!(rows[index], Row::Heading(..) | Row::Gap);
        self.details.leave_titles(rows.len(), is_going_up, is_title);
    }

    fn place(&self) -> Option<Location> {
        if self.focus == Focus::List {
            let index = self.changes.selected.checked_sub(1)?;
            return Some(self.found.changes.get(index)?.location.clone());
        }
        Some(match *self.rows.get(self.details.selected)? {
            Row::Problem(index) => self.found.problems[index].problem.start.clone(),
            Row::Usage(index, _) => self.found.usages[index].location.clone(),
            Row::Missing(index) => self.found.missing[index].location.clone(),
            Row::LostRoute(index) => self.found.lost_routes[index].location.clone(),
            Row::Route(index) => self.found.routes[index].location.clone(),
            Row::Test(index) => self.found.tests[index].location.clone(),
            Row::Heading(..) | Row::Gap => return None,
        })
    }

    pub fn press(&mut self, key: &KeyEvent) -> Vec<Effect> {
        match key.code {
            KeyCode::Char('a') => return self.switch_scope(),
            KeyCode::Char('t') => return self.run_tests(),
            KeyCode::Tab | KeyCode::BackTab => {
                self.focus = match self.focus {
                    Focus::List if !self.rows.is_empty() => Focus::Detail,
                    _ => Focus::List,
                };
            }
            KeyCode::Esc => self.focus = Focus::List,
            KeyCode::Enter if self.focus == Focus::List && self.changes.selected == 0 => {
                self.focus = Focus::Detail;
            }
            KeyCode::Enter => return self.place().map(Effect::Open).into_iter().collect(),
            KeyCode::Char('e') => {
                let place = self.place();
                let edit = place.map(|Location { file, line, .. }| Effect::Edit { file, line });
                return edit.into_iter().collect();
            }
            _ => {}
        }
        let Some(step) = Step::from_key(key) else {
            return Vec::new();
        };
        if self.focus == Focus::Detail {
            let before = self.details.selected;
            self.details.step(step, self.rows.len());
            self.leave_heading(self.details.selected < before);
            return Vec::new();
        }
        self.changes.step(step, self.length());
        self.details = List::default();
        self.arrange()
    }

    /// The selected test, or every test file that the selected change reaches.
    fn run_tests(&self) -> Vec<Effect> {
        let test = |index: usize, has_name: bool| {
            let test = &self.found.tests[index];
            Test {
                file: test.location.file.clone(),
                name: has_name.then(|| test.name.clone()),
            }
        };
        let tests: Vec<_> = match (self.focus, self.rows.get(self.details.selected)) {
            (Focus::Detail, Some(Row::Test(index))) => vec![test(*index, true)],
            _ => {
                let reached = self.found.tests_of(self.selected());
                reached.map(|index| test(index, false)).collect()
            }
        };
        if tests.is_empty() {
            return Vec::new();
        }
        vec![Effect::Look(Look::Tests(tests))]
    }

    fn switch_scope(&mut self) -> Vec<Effect> {
        self.scope = match self.scope {
            ImpactScope::Uncommitted => ImpactScope::Staged,
            ImpactScope::Staged => ImpactScope::Branch,
            ImpactScope::Branch => ImpactScope::Uncommitted,
        };
        self.found = Findings::default();
        self.focus = Focus::List;
        self.changes = List::default();
        self.details = List::default();
        self.rows.clear();
        self.is_outdated = true;
        self.update()
    }

    pub fn hints(&self) -> Vec<(&'static str, &'static str)> {
        let next = match self.scope {
            ImpactScope::Uncommitted => "only staged",
            ImpactScope::Staged => "whole branch",
            ImpactScope::Branch => "not committed",
        };
        if self.found.is_empty() {
            return vec![("a", next)];
        }
        let mut hints = match self.focus {
            Focus::List if self.changes.selected == 0 => vec![("enter", "look closer")],
            Focus::List => vec![
                ("enter", "open code"),
                ("tab", "what it reaches"),
                ("e", "edit"),
            ],
            Focus::Detail => vec![("enter", "open code"), ("tab", "changes"), ("e", "edit")],
        };
        if !self.found.tests.is_empty() {
            hints.push(("t", "run tests"));
        }
        hints.push(("a", next));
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
        let [side, main] = halves(body, 40, self.focus);
        fill(frame, title, theme.bar);
        fill(frame, side, theme.side);
        fill(frame, main, theme.base);
        let title = padded(title);
        let (left, right) = (self.summary(theme), self.progress(is_loading, theme));
        frame.render_widget(row(left, right, title.width), title);
        if self.found.is_empty() {
            let text = self.empty_reason(is_loading);
            fill(frame, body, theme.base);
            return note(frame, padded(body), &text, theme);
        }
        if side.width > 0 {
            self.draw_changes(frame, side, theme);
        }
        if main.width > 0 {
            if self.rows.is_empty() {
                let text = if self.is_running {
                    "Looking"
                } else {
                    "Nothing else uses it"
                };
                return note(frame, padded(main), text, theme);
            }
            self.draw_details(frame, main, root, theme);
        }
    }

    fn summary(&self, theme: &Theme) -> Vec<Span<'static>> {
        let scope = match self.scope {
            ImpactScope::Uncommitted => "Not committed",
            ImpactScope::Staged => "Staged",
            ImpactScope::Branch => "This branch",
        };
        let mut spans = vec![Span::styled(scope, theme.strong)];
        if self.found.is_empty() {
            return spans;
        }
        for text in self.found.broken() {
            spans.push(Span::styled(format!("  {text}"), theme.bad));
        }
        if self.found.breaks() == 0 && self.found.is_complete {
            spans.push(Span::styled("  breaks nothing", theme.good));
        }
        let base = format!("  compared with {}", printable(self.found.base.as_bytes()));
        spans.push(Span::styled(base, theme.muted));
        spans
    }

    fn progress(&self, is_loading: bool, theme: &Theme) -> Vec<Span<'static>> {
        if self.is_running && !is_loading {
            let found = if self.found.is_complete {
                &self.incoming
            } else {
                &self.found
            };
            let text = match found.total {
                0 => "looking".to_owned(),
                total => format!("checked {} of {total}", found.done),
            };
            return vec![Span::styled(text, theme.warn)];
        }
        if self.found.is_partial {
            return vec![Span::styled(
                "reaches further than was followed",
                theme.warn,
            )];
        }
        if let Some(package) = self.found.unseen_packages.first() {
            let text = format!(
                "users of {} see its last build",
                printable(package.as_bytes())
            );
            return vec![Span::styled(text, theme.warn)];
        }
        Vec::new()
    }

    fn empty_reason(&self, is_loading: bool) -> String {
        if let Some(reason) = &self.failure {
            return printable(reason.as_bytes());
        }
        if is_loading {
            return "Waiting for the project to load".to_owned();
        }
        if !self.found.is_complete {
            return "Looking".to_owned();
        }
        let nothing = match self.scope {
            ImpactScope::Uncommitted => "No code has changed since the last commit",
            ImpactScope::Staged => "No code is staged",
            ImpactScope::Branch => "This branch changes no code",
        };
        match self.found.skipped {
            0 => nothing.to_owned(),
            skipped => format!("{nothing}, only {}", count(skipped as usize, "other file")),
        }
    }

    fn draw_changes(&mut self, frame: &mut Frame, area: Rect, theme: &Theme) {
        let look = ListLook::new(theme, self.focus == Focus::List);
        let (found, tallies, length) = (&self.found, &self.tallies, self.length());
        self.changes
            .draw(frame, area, length, look, |index, width| {
                let of = |index: usize| tallies.get(index).copied().unwrap_or_default();
                let reached = tally(of(index), of(0), theme);
                let Some(change) = index.checked_sub(1).map(|index| &found.changes[index]) else {
                    let all = vec![Span::styled(" All changes", theme.strong)];
                    return row(all, reached, width);
                };
                let (letter, style) = letter_of(change.edit, theme);
                let mut left = vec![
                    Span::styled(format!(" {letter} "), style),
                    Span::raw(printable(change.name.as_bytes())),
                ];
                if let Some(container) = &change.container {
                    let container = format!("  {}", printable(container.as_bytes()));
                    left.push(Span::styled(container, theme.muted));
                }
                row(left, reached, width)
            });
    }

    fn draw_details(&mut self, frame: &mut Frame, area: Rect, root: &Path, theme: &Theme) {
        let look = ListLook::new(theme, self.focus == Focus::Detail);
        let (found, rows, lines) = (&self.found, &self.rows, &self.lines);
        let place = |place: &Location, theme: &Theme| {
            let text = format!("{}:{}", short_name(root, &place.file), place.line);
            vec![Span::styled(text, theme.muted)]
        };
        let broken = |text: &str, at: &Location, width| {
            let text = Span::raw(format!("   {}", printable(text.as_bytes())));
            row(vec![text], place(at, theme), width)
        };
        self.details
            .draw(frame, area, rows.len(), look, |index, width| {
                let (text, at) = match &rows[index] {
                    Row::Gap => return Line::raw(""),
                    Row::Heading(title, count) => {
                        let is_good = title.ends_with("run it") || *title == "Used by";
                        let style = if is_good { theme.strong } else { theme.bad };
                        let count = Span::styled(format!("  {count}"), theme.muted);
                        return Line::from(vec![Span::styled(format!(" {title}"), style), count]);
                    }
                    Row::Problem(index) => {
                        let problem = &found.problems[*index].problem;
                        let first = problem.message.lines().next().unwrap_or_default();
                        (first, &problem.start)
                    }
                    Row::Missing(index) => {
                        let missing = &found.missing[*index];
                        let text = format!(
                            "{} for {} in {}",
                            missing.needs, missing.class, missing.module
                        );
                        return broken(&text, &missing.location, width);
                    }
                    Row::LostRoute(index) => {
                        let lost = &found.lost_routes[*index];
                        let text = format!("{:<8}{}", lost.method, lost.path);
                        let text = match lost.guards.as_slice() {
                            [] => text,
                            guards => format!("{text}  {}", guards.join(", ")),
                        };
                        return broken(&text, &lost.location, width);
                    }
                    Row::Route(index) => {
                        let route = &found.routes[*index];
                        let method = format!("   {:<8}", route.method);
                        let path = Span::raw(printable(route.path.as_bytes()));
                        let left = vec![Span::styled(method, theme.muted), path];
                        return row(left, place(&route.location, theme), width);
                    }
                    Row::Usage(index, line) => {
                        let text = lines.get(*line).map_or("", String::as_str);
                        (text, &found.usages[*index].location)
                    }
                    Row::Test(index) => {
                        let test = &found.tests[*index];
                        (test.name.as_str(), &test.location)
                    }
                };
                let text = Span::raw(format!("   {}", printable(text.as_bytes())));
                row(vec![text], place(at, theme), width)
            });
    }
}

fn letter_of(edit: EditKind, theme: &Theme) -> (&'static str, Style) {
    let kind = match edit {
        EditKind::Added => Kind::Added,
        EditKind::Changed => Kind::Modified,
        EditKind::Removed => Kind::Deleted,
    };
    letter(kind, theme)
}

/// Two columns, wide enough for the largest numbers, which are those of all changes.
fn tally(tally: Tally, widest: Tally, theme: &Theme) -> Vec<Span<'static>> {
    let usages = |tally: Tally| match tally.usages {
        0 => String::new(),
        usages => count(usages, "use"),
    };
    let width = usages(widest).len();
    let mut spans = vec![Span::styled(
        format!("  {:<width$} ", usages(tally)),
        theme.muted,
    )];
    if tally.breaks > 0 {
        let breaks = Span::styled(format!("breaks {}", tally.breaks), theme.bad);
        spans.insert(0, breaks);
    }
    spans
}
