use knockon_git::Commit;
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::text::Span;

use crate::text::{age, printable};
use crate::theme::Theme;
use crate::widgets::{List, ListLook, Step, note, padded, row};
use crate::work::LOG_PAGE;

const LOAD_AHEAD: usize = 60;

/// A list of commits that loads more while the user scrolls.
#[derive(Debug, Default)]
pub struct Commits {
    items: Vec<Commit>,
    list: List,
    is_loaded: bool,
    is_complete: bool,
    is_loading: bool,
}

impl Commits {
    pub fn update(&mut self, skip: usize, page: Vec<Commit>) {
        self.is_loading = false;
        self.is_loaded = true;
        if skip > 0 && skip == self.items.len() {
            self.is_complete = page.len() < LOG_PAGE;
            self.items.extend(page);
            return;
        }
        // Unchanged history keeps the pages that are already here.
        let same = |new: &Commit, old: &Commit| new.hash == old.hash && new.names == old.names;
        let is_same = !page.is_empty()
            && page.len() <= self.items.len()
            && page
                .iter()
                .zip(&self.items)
                .all(|(new, old)| same(new, old));
        if skip > 0 || is_same {
            return;
        }
        let selected = self.selected().map(|commit| commit.hash.clone());
        self.is_complete = page.len() < LOG_PAGE;
        self.items = page;
        // At the top, the newest commit is what the user is following.
        if self.list.selected > 0 {
            let place = self
                .items
                .iter()
                .position(|commit| Some(&commit.hash) == selected.as_ref());
            self.list.selected = place.unwrap_or(0);
        }
    }

    pub fn step(&mut self, step: Step) {
        self.list.step(step, self.items.len());
    }

    pub fn selected(&self) -> Option<&Commit> {
        self.items.get(self.list.selected)
    }

    /// Where the next page starts, once the cursor gets near the end.
    pub fn next_page(&mut self) -> Option<usize> {
        let is_near_end = self.list.selected + LOAD_AHEAD >= self.items.len();
        if self.is_complete || self.is_loading || !self.is_loaded || !is_near_end {
            return None;
        }
        self.is_loading = true;
        Some(self.items.len())
    }

    pub fn draw(&mut self, frame: &mut Frame, area: Rect, look: ListLook, now: i64, theme: &Theme) {
        if self.items.is_empty() {
            let text = if self.is_loaded {
                "No commits yet"
            } else {
                "Reading history"
            };
            return note(frame, padded(area), text, theme);
        }
        let items = &self.items;
        self.list
            .draw(frame, area, items.len(), look, |index, width| {
                let commit = &items[index];
                let mut left = vec![Span::styled(format!(" {} ", commit.short), theme.muted)];
                for name in &commit.names {
                    let (name, style) = match name.strip_prefix("tag: ") {
                        Some(tag) => (tag, theme.warn),
                        None => (name.as_str(), theme.accent),
                    };
                    left.push(Span::styled(
                        format!("{} ", printable(name.as_bytes())),
                        style,
                    ));
                }
                left.push(Span::raw(printable(commit.subject.as_bytes())));
                let author = commit.author.split_whitespace().next().unwrap_or_default();
                let right = vec![
                    Span::styled(printable(author.as_bytes()), theme.muted),
                    Span::styled(format!(" {:>3}", age(commit.time, now)), theme.muted),
                ];
                row(left, right, width)
            });
    }
}
