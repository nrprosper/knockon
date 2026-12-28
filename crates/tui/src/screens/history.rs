use knockon_git::{Commit, CommitDetail, GitError};
use ratatui::Frame;
use ratatui::crossterm::event::{KeyCode, KeyEvent};
use ratatui::layout::Rect;

use super::commits::Commits;
use super::{Focus, halves, open_code};
use crate::effect::Effect;
use crate::theme::Theme;
use crate::widgets::{Document, ListLook, Pane, Step, fill};
use crate::work::Look;

/// Commits of the current branch and what the selected one changed.
#[derive(Debug, Default)]
pub struct History {
    pub focus: Focus,
    commits: Commits,
    pane: Pane,
    shown: Option<String>,
}

impl History {
    pub fn press(&mut self, key: &KeyEvent) -> Vec<Effect> {
        match (key.code, self.focus) {
            (KeyCode::Tab | KeyCode::Enter | KeyCode::Right, Focus::List) => {
                if self.pane.document().is_some() {
                    self.focus = Focus::Detail;
                }
            }
            (KeyCode::Tab | KeyCode::Esc | KeyCode::Left, Focus::Detail) => {
                self.focus = Focus::List;
            }
            (KeyCode::Enter, Focus::Detail) => return open_code(&self.pane),
            (KeyCode::Char('e'), Focus::Detail) => return self.open(),
            (KeyCode::Char('b'), Focus::Detail) => return self.blame(),
            (_, Focus::Detail) => self.pane.press(key),
            (_, Focus::List) => {
                if let Some(step) = Step::from_key(key) {
                    self.commits.step(step);
                    return self.look();
                }
            }
        }
        Vec::new()
    }

    pub fn update(&mut self, skip: usize, page: Vec<Commit>) -> Vec<Effect> {
        self.commits.update(skip, page);
        self.look()
    }

    pub fn show(&mut self, hash: &str, detail: Result<CommitDetail, GitError>, now: i64) {
        if self
            .commits
            .selected()
            .is_none_or(|commit| commit.hash != hash)
        {
            return;
        }
        let title = self
            .commits
            .selected()
            .map_or_else(String::new, |commit| commit.short.clone());
        let document = detail
            .map(|detail| Document::of_commit(detail, now))
            .map_err(|error| error.to_string());
        self.pane.show(title, document);
    }

    // A commit never changes, so the one on screen isn't read again.
    fn look(&mut self) -> Vec<Effect> {
        let mut effects = Vec::new();
        let selected = self.commits.selected().map(|commit| commit.hash.clone());
        if selected.is_some() && selected != self.shown {
            effects.extend(
                selected
                    .clone()
                    .map(|hash| Effect::Look(Look::Commit(hash))),
            );
            self.shown = selected;
        }
        let page = self.commits.next_page();
        effects.extend(page.map(|skip| Effect::Look(Look::Log { skip })));
        effects
    }

    fn open(&self) -> Vec<Effect> {
        let place = self.pane.place();
        let edit = place.map(|(file, line)| Effect::Edit {
            file: file.to_owned(),
            line,
        });
        edit.into_iter().collect()
    }

    fn blame(&self) -> Vec<Effect> {
        let (Some((file, _)), Some(commit)) = (self.pane.place(), self.commits.selected()) else {
            return Vec::new();
        };
        let look = Look::Blame(file.to_owned(), Some(commit.hash.clone()));
        vec![Effect::Look(look)]
    }

    pub fn draw(&mut self, frame: &mut Frame, area: Rect, now: i64, theme: &Theme) {
        let [side, main] = halves(area, 44, self.focus);
        fill(frame, side, theme.side);
        fill(frame, main, theme.base);
        if side.width > 0 {
            let look = ListLook::new(theme, self.focus == Focus::List);
            self.commits.draw(frame, side, look, now, theme);
        }
        if main.width > 0 {
            self.pane
                .draw(frame, main, self.focus == Focus::Detail, theme);
        }
    }
}
