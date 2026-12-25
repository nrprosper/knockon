use knockon_git::{Branch, Commit, GitError, Place};
use ratatui::Frame;
use ratatui::crossterm::event::{KeyCode, KeyEvent};
use ratatui::layout::Rect;
use ratatui::text::{Line, Span};

use super::commits::Commits;
use super::{Focus, halves};
use crate::effect::Effect;
use crate::text::{age, printable};
use crate::theme::Theme;
use crate::widgets::{List, ListLook, Step, fill, note, padded, row};
use crate::work::{Action, Look};

/// Branches, and the recent commits of the selected one.
#[derive(Debug, Default)]
pub struct Branches {
    items: Option<Result<Vec<Branch>, String>>,
    list: List,
    commits: Commits,
    shown: Option<String>,
}

impl Branches {
    pub fn press(&mut self, key: &KeyEvent) -> Vec<Effect> {
        if key.code == KeyCode::Enter {
            let branch = self.selected().filter(|branch| !branch.is_current);
            let preview = branch.map(|branch| Effect::Act(Action::PreviewSwitch(branch.clone())));
            return preview.into_iter().collect();
        }
        let Some(step) = Step::from_key(key) else {
            return Vec::new();
        };
        self.list.step(step, self.branches().len());
        self.look()
    }

    pub fn update(&mut self, branches: Result<Vec<Branch>, GitError>) -> Vec<Effect> {
        let before = self.selected().map(Branch::full_name);
        self.items = Some(branches.map_err(|error| error.to_string()));
        let branches = self.branches();
        let same = branches
            .iter()
            .position(|branch| Some(branch.full_name()) == before);
        let current = || branches.iter().position(|branch| branch.is_current);
        self.list.selected = same.or_else(current).unwrap_or(0);
        self.shown = None;
        self.look()
    }

    pub fn show(&mut self, name: &str, commits: Vec<Commit>) {
        if self.shown.as_deref() == Some(name) {
            self.commits = Commits::default();
            self.commits.update(0, commits);
        }
    }

    fn branches(&self) -> &[Branch] {
        match &self.items {
            Some(Ok(branches)) => branches,
            _ => &[],
        }
    }

    fn selected(&self) -> Option<&Branch> {
        self.branches().get(self.list.selected)
    }

    fn look(&mut self) -> Vec<Effect> {
        let name = self.selected().map(Branch::full_name);
        if name == self.shown {
            return Vec::new();
        }
        self.shown.clone_from(&name);
        name.map(|name| Effect::Look(Look::BranchLog(name)))
            .into_iter()
            .collect()
    }

    pub fn draw(&mut self, frame: &mut Frame, area: Rect, now: i64, theme: &Theme) {
        let [side, main] = halves(area, 44, Focus::List);
        fill(frame, side, theme.side);
        fill(frame, main, theme.base);
        match &self.items {
            None => note(frame, padded(side), "Reading branches", theme),
            Some(Err(problem)) => {
                let problem = Line::styled(problem.as_str(), theme.bad);
                frame.render_widget(problem, padded(side));
            }
            Some(Ok(branches)) if branches.is_empty() => {
                note(frame, padded(side), "No branches yet", theme);
            }
            Some(Ok(branches)) => {
                let look = ListLook::new(theme, true);
                self.list
                    .draw(frame, side, branches.len(), look, |index, width| {
                        branch_row(&branches[index], width, now, theme)
                    });
            }
        }
        if main.width > 0 && self.shown.is_some() {
            // Only a preview, so nothing in it is marked as selected.
            let look = ListLook {
                selected: theme.base,
                scroll: theme.faint,
            };
            self.commits.draw(frame, main, look, now, theme);
        }
    }
}

fn branch_row(branch: &Branch, width: u16, now: i64, theme: &Theme) -> Line<'static> {
    let mark = if branch.is_current { " * " } else { "   " };
    let name = printable(branch.name.as_bytes());
    let name = match (branch.is_current, branch.place) {
        (true, _) => Span::styled(name, theme.strong),
        (_, Place::Local) => Span::raw(name),
        (_, Place::Remote) => Span::styled(name, theme.muted),
    };
    let mut right = distance(branch.tracking.ahead, branch.tracking.behind, theme);
    if branch.tracking.is_gone {
        right.push(Span::styled("remote deleted", theme.warn));
    }
    right.push(Span::styled(
        format!(" {:>3}", age(branch.time, now)),
        theme.muted,
    ));
    row(vec![Span::styled(mark, theme.good), name], right, width)
}

/// How far a branch is ahead of and behind its remote.
pub fn distance(ahead: u32, behind: u32, theme: &Theme) -> Vec<Span<'static>> {
    [(ahead, "↑", theme.accent), (behind, "↓", theme.warn)]
        .into_iter()
        .filter(|(count, ..)| *count > 0)
        .map(|(count, arrow, style)| Span::styled(format!(" {arrow}{count}"), style))
        .collect()
}
