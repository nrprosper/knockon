use std::path::PathBuf;

use knockon_git::{Blame, CommitDetail, GitError};
use ratatui::Frame;
use ratatui::crossterm::event::{KeyCode, KeyEvent};
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::text::{Line, Span};

use crate::effect::Effect;
use crate::text::{age, printable};
use crate::theme::Theme;
use crate::widgets::{Document, List, ListLook, Pane, Step, fill, padded, row};
use crate::work::Look;

const AUTHOR_WIDTH: usize = 12;

/// Who last changed each line of a file. Enter shows the whole commit.
#[derive(Debug)]
pub struct BlamePage {
    file: PathBuf,
    blame: Blame,
    list: List,
    commit: Option<(String, Pane)>,
}

impl BlamePage {
    pub fn new(file: PathBuf, blame: Blame) -> Self {
        Self {
            file,
            blame,
            list: List::default(),
            commit: None,
        }
    }

    /// Returns `None` when the page should close.
    pub fn press(&mut self, key: &KeyEvent) -> Option<Vec<Effect>> {
        if let Some((_, pane)) = &mut self.commit {
            if key.code == KeyCode::Esc {
                self.commit = None;
            } else {
                pane.press(key);
            }
            return Some(Vec::new());
        }
        match key.code {
            KeyCode::Esc | KeyCode::Char('b') => return None,
            KeyCode::Enter => return Some(self.open_commit()),
            KeyCode::Char('e') => {
                let line = u32::try_from(self.list.selected + 1).unwrap_or(1);
                let file = self.file.clone();
                return Some(vec![Effect::Edit { file, line }]);
            }
            _ => {}
        }
        if let Some(step) = Step::from_key(key) {
            self.list.step(step, self.blame.lines.len());
        }
        Some(Vec::new())
    }

    pub fn show(&mut self, hash: &str, detail: Result<CommitDetail, GitError>, now: i64) {
        if let Some((_, pane)) = self.commit.as_mut().filter(|(wanted, _)| wanted == hash) {
            let title = hash.chars().take(8).collect();
            let document = detail
                .map(|detail| Document::of_commit(detail, now))
                .map_err(|error| error.to_string());
            pane.show(title, document);
        }
    }

    pub fn shows_commit(&self) -> bool {
        self.commit.is_some()
    }

    fn open_commit(&mut self) -> Vec<Effect> {
        let Some(line) = self.blame.lines.get(self.list.selected) else {
            return Vec::new();
        };
        let commit = &self.blame.commits[line.commit];
        if commit.is_uncommitted() {
            return Vec::new();
        }
        self.commit = Some((commit.hash.clone(), Pane::default()));
        vec![Effect::Look(Look::Commit(commit.hash.clone()))]
    }

    pub fn draw(&mut self, frame: &mut Frame, area: Rect, now: i64, theme: &Theme) {
        if let Some((_, pane)) = &mut self.commit {
            return pane.draw(frame, area, true, theme);
        }
        let [title, body] =
            Layout::vertical([Constraint::Length(1), Constraint::Min(0)]).areas(area);
        fill(frame, area, theme.base);
        fill(frame, title, theme.bar);
        let name = printable(self.file.as_os_str().as_encoded_bytes());
        let line = self.blame.lines.get(self.list.selected);
        let subject = match line.map(|line| &self.blame.commits[line.commit]) {
            Some(commit) if commit.is_uncommitted() => "Not committed yet",
            Some(commit) => commit.subject.as_str(),
            None => "",
        };
        let left = vec![
            Span::styled(name, theme.strong),
            Span::styled(format!("  {}", printable(subject.as_bytes())), theme.muted),
        ];
        let title = padded(title);
        frame.render_widget(row(left, Vec::new(), title.width), title);

        let blame = &self.blame;
        let digits = blame.lines.len().to_string().len();
        let look = ListLook::new(theme, true);
        self.list
            .draw(frame, body, blame.lines.len(), look, |index, width| {
                blame_row(blame, index, digits, width, now, theme)
            });
    }
}

// The author is named once per block of lines, so changes of hand stand out.
fn blame_row(
    blame: &Blame,
    index: usize,
    digits: usize,
    width: u16,
    now: i64,
    theme: &Theme,
) -> Line<'static> {
    let line = &blame.lines[index];
    let commit = &blame.commits[line.commit];
    let starts_block = index == 0 || blame.lines[index - 1].commit != line.commit;
    let (author, time) = match (starts_block, commit.is_uncommitted()) {
        (false, _) => (String::new(), String::new()),
        (true, true) => ("uncommitted".to_owned(), String::new()),
        (true, false) => (printable(commit.author.as_bytes()), age(commit.time, now)),
    };
    let author = Line::from(author);
    let author = row(author.spans, Vec::new(), 12).to_string();
    let style = if commit.is_uncommitted() {
        theme.warn
    } else {
        theme.muted
    };
    let left = vec![
        Span::styled(format!(" {author:<AUTHOR_WIDTH$} {time:>3} "), style),
        Span::styled(format!("{:>digits$}  ", index + 1), theme.faint),
        Span::raw(printable(&line.text)),
    ];
    row(left, Vec::new(), width)
}
