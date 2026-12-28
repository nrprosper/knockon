use std::path::Path;

use knockon_git::{Change, Diff, GitError, Kind, Side, Status};
use ratatui::Frame;
use ratatui::crossterm::event::{KeyCode, KeyEvent};
use ratatui::layout::Rect;
use ratatui::style::Style;
use ratatui::text::{Line, Span};

use super::{Focus, halves, open_code};
use crate::effect::Effect;
use crate::text::{count, printable};
use crate::theme::Theme;
use crate::widgets::{Document, List, ListLook, Pane, Step, fill, note, padded, row};
use crate::work::{Action, Look};

/// Changed files and the diff of the selected one.
#[derive(Debug, Default)]
pub struct Changes {
    pub focus: Focus,
    status: Option<Result<Status, String>>,
    rows: Vec<Row>,
    list: List,
    pane: Pane,
    /// Staging moves lines, so hunks can't be staged until the new diff is here.
    is_outdated: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Row {
    Heading(Section),
    File(Section, usize),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Section {
    Conflicts,
    Staged,
    Changes,
    New,
}

impl Section {
    const ALL: [Self; 4] = [Self::Conflicts, Self::Staged, Self::Changes, Self::New];

    fn title(self) -> &'static str {
        match self {
            Self::Conflicts => "Conflicts",
            Self::Staged => "Staged",
            Self::Changes => "Changes",
            Self::New => "New files",
        }
    }

    fn side(self) -> Side {
        if self == Self::Staged {
            Side::Staged
        } else {
            Side::Unstaged
        }
    }

    fn contains(self, change: &Change) -> bool {
        match self {
            Self::Conflicts => change.is_conflict,
            Self::Staged => !change.is_conflict && change.staged.is_some(),
            Self::Changes => {
                let is_edited = change.unstaged.is_some_and(|kind| kind != Kind::Untracked);
                !change.is_conflict && is_edited
            }
            Self::New => change.unstaged == Some(Kind::Untracked),
        }
    }
}

impl Changes {
    pub fn press(&mut self, key: &KeyEvent) -> Vec<Effect> {
        match (key.code, self.focus) {
            (KeyCode::Tab, Focus::List) | (KeyCode::Enter | KeyCode::Right, Focus::List) => {
                if self.pane.document().is_some() {
                    self.focus = Focus::Detail;
                }
            }
            (KeyCode::Tab | KeyCode::Esc | KeyCode::Left, Focus::Detail) => {
                self.focus = Focus::List;
            }
            (KeyCode::Char(' '), Focus::List) => return self.stage_selected(),
            (KeyCode::Char(' '), Focus::Detail) => return self.stage_hunk(),
            (KeyCode::Char('a'), _) => return self.stage_all(),
            (KeyCode::Char('u'), _) if key.modifiers.is_empty() => {
                return self.act(Action::Unstage, |row| row == Section::Staged);
            }
            (KeyCode::Enter, Focus::Detail) => return open_code(&self.pane),
            (KeyCode::Char('e'), _) => return self.open(),
            (KeyCode::Char('b'), _) => return self.blame(),
            (_, Focus::Detail) => self.pane.press(key),
            (_, Focus::List) => {
                if let Some(step) = Step::from_key(key) {
                    self.list.step(step, self.rows.len());
                    return self.look();
                }
            }
        }
        Vec::new()
    }

    pub fn update(&mut self, status: Result<Status, GitError>) -> Vec<Effect> {
        let before = self
            .selected()
            .map(|(section, change)| (section, change.path.clone()));
        let is_first = !matches!(self.status, Some(Ok(_)));
        self.status = Some(status.map_err(|error| error.to_string()));
        self.rows = self.arrange();
        let same = before.and_then(|(section, path)| self.find(section, &path));
        if let Some(index) = same {
            self.list.selected = index;
        } else {
            if is_first {
                self.list.selected = 1;
            }
            self.list.clamp(self.rows.len());
            self.leave_heading();
            self.focus = Focus::List;
        }
        self.look()
    }

    pub fn show(&mut self, change: &Change, side: Side, diff: Result<Diff, GitError>) {
        let is_wanted = self
            .selected()
            .is_some_and(|(section, selected)| section.side() == side && selected == change);
        if is_wanted {
            let title = name_of(&change.path);
            let document = diff
                .map(Document::of_diff)
                .map_err(|error| error.to_string());
            self.pane.show(title, document);
            self.is_outdated = false;
        }
    }

    /// What the space key would do now, in words.
    pub fn space_action(&self) -> Option<&'static str> {
        let section = match self.rows.get(self.list.selected)? {
            Row::Heading(section) | Row::File(section, _) => *section,
        };
        let is_hunk = self.focus == Focus::Detail;
        Some(match section {
            Section::Staged if is_hunk => "unstage hunk",
            Section::Staged => "unstage",
            Section::Changes if is_hunk => "stage hunk",
            Section::Conflicts => "mark as solved",
            Section::Changes | Section::New => "stage",
        })
    }

    pub fn paths(&self) -> impl Iterator<Item = &Path> {
        self.changes().iter().map(|change| change.path.as_path())
    }

    pub fn count(&self) -> usize {
        self.changes().len()
    }

    pub fn staged_count(&self) -> usize {
        self.files_in(|section| section == Section::Staged).len()
    }

    /// After a refusal nothing moved, so the diff on screen still holds.
    pub fn retry(&mut self) {
        self.is_outdated = false;
    }

    fn changes(&self) -> &[Change] {
        match &self.status {
            Some(Ok(status)) => &status.changes,
            _ => &[],
        }
    }

    fn arrange(&self) -> Vec<Row> {
        let mut rows = Vec::new();
        for section in Section::ALL {
            let changes = self.changes().iter().enumerate();
            let mut files = changes
                .filter(|(_, change)| section.contains(change))
                .map(|(index, _)| Row::File(section, index))
                .peekable();
            if files.peek().is_some() {
                rows.push(Row::Heading(section));
                rows.extend(files);
            }
        }
        rows
    }

    fn find(&self, section: Section, path: &Path) -> Option<usize> {
        self.rows.iter().position(|row| match row {
            Row::File(found, index) => *found == section && self.changes()[*index].path == path,
            Row::Heading(_) => false,
        })
    }

    // After staging the last file of a section, the cursor goes on to the next file.
    fn leave_heading(&mut self) {
        if matches!(self.rows.get(self.list.selected), Some(Row::Heading(_))) {
            self.list.selected += 1;
        }
    }

    fn selected(&self) -> Option<(Section, &Change)> {
        match self.rows.get(self.list.selected)? {
            Row::File(section, index) => Some((*section, &self.changes()[*index])),
            Row::Heading(_) => None,
        }
    }

    fn look(&mut self) -> Vec<Effect> {
        let Some((section, change)) = self.selected() else {
            self.pane.clear();
            return Vec::new();
        };
        vec![Effect::Look(Look::Diff(change.clone(), section.side()))]
    }

    fn files_in(&self, wanted: impl Fn(Section) -> bool) -> Vec<Change> {
        let files = self.rows.iter().filter_map(|row| match row {
            Row::File(section, index) if wanted(*section) => Some(self.changes()[*index].clone()),
            _ => None,
        });
        files.collect()
    }

    fn act(
        &mut self,
        action: fn(Vec<Change>) -> Action,
        wanted: impl Fn(Section) -> bool,
    ) -> Vec<Effect> {
        let files = self.files_in(wanted);
        if files.is_empty() {
            return Vec::new();
        }
        self.is_outdated = true;
        vec![Effect::Act(action(files))]
    }

    // A conflict is only staged one by one, because staging says that it is solved.
    fn stage_all(&mut self) -> Vec<Effect> {
        self.act(Action::Stage, |section| {
            matches!(section, Section::Changes | Section::New)
        })
    }

    fn stage_selected(&mut self) -> Vec<Effect> {
        let Some(selected) = self.rows.get(self.list.selected).copied() else {
            return Vec::new();
        };
        let (section, files) = match selected {
            Row::Heading(Section::Conflicts) => return Vec::new(),
            Row::Heading(heading) => (heading, self.files_in(|section| section == heading)),
            Row::File(section, index) => (section, vec![self.changes()[index].clone()]),
        };
        self.is_outdated = true;
        vec![Effect::Act(match section {
            Section::Staged => Action::Unstage(files),
            _ => Action::Stage(files),
        })]
    }

    fn stage_hunk(&mut self) -> Vec<Effect> {
        let Some((section, _)) = self.selected() else {
            return Vec::new();
        };
        // New files and conflicts have no hunks that Git could stage alone.
        if matches!(section, Section::New | Section::Conflicts) {
            return self.stage_selected();
        }
        let (Some(document), Some(hunk)) = (self.pane.document(), self.pane.hunk()) else {
            return Vec::new();
        };
        if self.is_outdated {
            return Vec::new();
        }
        let diff = Box::new(document.diff.clone());
        self.is_outdated = true;
        vec![Effect::Act(match section {
            Section::Staged => Action::UnstageHunk(diff, hunk),
            _ => Action::StageHunk(diff, hunk),
        })]
    }

    fn open(&self) -> Vec<Effect> {
        let Some((_, change)) = self.selected() else {
            return Vec::new();
        };
        let first_change = || {
            let document = self.pane.document()?;
            document.place(document.first_change()?)
        };
        let place = match self.focus {
            Focus::Detail => self.pane.place(),
            Focus::List => first_change(),
        };
        vec![Effect::Edit {
            file: change.path.clone(),
            line: place.map_or(1, |(_, line)| line),
        }]
    }

    fn blame(&self) -> Vec<Effect> {
        match self.selected() {
            Some((section, change)) if section != Section::New => {
                vec![Effect::Look(Look::Blame(change.path.clone(), None))]
            }
            _ => Vec::new(),
        }
    }

    pub fn draw(&mut self, frame: &mut Frame, area: Rect, theme: &Theme) {
        let [side, main] = halves(area, 34, self.focus);
        fill(frame, side, theme.side);
        fill(frame, main, theme.base);
        match &self.status {
            None => note(frame, padded(side), "Reading changes", theme),
            Some(Err(problem)) => {
                let problem = Line::styled(problem.as_str(), theme.bad);
                frame.render_widget(problem, padded(side));
            }
            Some(Ok(_)) if self.rows.is_empty() => {
                note(frame, padded(side), "Nothing has changed", theme);
            }
            Some(Ok(_)) => self.draw_list(frame, side, theme),
        }
        if main.width == 0 {
            return;
        }
        match self.rows.get(self.list.selected) {
            Some(Row::File(..)) => {
                let is_focused = self.focus == Focus::Detail;
                self.pane.draw(frame, main, is_focused, theme);
            }
            Some(Row::Heading(section)) => {
                let files = self.files_in(|found| found == *section).len();
                draw_section(frame, main, *section, files, theme);
            }
            None => {}
        }
    }

    fn draw_list(&mut self, frame: &mut Frame, area: Rect, theme: &Theme) {
        let look = ListLook::new(theme, self.focus == Focus::List);
        let Some(Ok(status)) = &self.status else {
            return;
        };
        let rows = &self.rows;
        self.list
            .draw(frame, area, rows.len(), look, |index, width| {
                match rows[index] {
                    Row::Heading(section) => {
                        let in_section =
                            |row: &&Row| matches!(row, Row::File(found, _) if *found == section);
                        let files = rows.iter().filter(in_section).count();
                        let title = Span::styled(format!(" {}", section.title()), theme.strong);
                        let files = Span::styled(files.to_string(), theme.muted);
                        row(vec![title], vec![files], width)
                    }
                    Row::File(section, index) => {
                        file_row(&status.changes[index], section, width, theme)
                    }
                }
            });
    }
}

fn draw_section(frame: &mut Frame, area: Rect, section: Section, files: usize, theme: &Theme) {
    let bar = Rect {
        height: area.height.min(1),
        ..area
    };
    fill(frame, bar, theme.bar);
    note(frame, padded(bar), section.title(), theme);
    let files = count(files, "file");
    let text = match section {
        Section::Conflicts => format!("{files} to solve. Fix each one, then mark it with space."),
        Section::Staged => format!("{files} in the next commit. Space takes them all out."),
        Section::Changes | Section::New => format!("{files} not staged. Space stages them all."),
    };
    let body = Rect {
        y: area.y + 2,
        height: 1,
        ..area
    };
    if area.height > 2 {
        note(frame, padded(body), &text, theme);
    }
}

fn file_row(change: &Change, section: Section, width: u16, theme: &Theme) -> Line<'static> {
    let kind = match section {
        Section::Staged => change.staged,
        _ => change.unstaged,
    };
    let (letter, style) = match kind {
        _ if change.is_conflict => ("!", theme.bad),
        Some(kind) => letter(kind, theme),
        None => (" ", Style::new()),
    };
    let name = change.path.file_name().map_or_else(
        || name_of(&change.path),
        |name| printable(name.as_encoded_bytes()),
    );
    let mut left = vec![Span::raw(format!("  {name}"))];
    if let Some(original) = change
        .original
        .as_deref()
        .filter(|_| section == Section::Staged)
    {
        left.push(Span::styled(
            format!("  was {}", name_of(original)),
            theme.muted,
        ));
    } else if let Some(folder) = change
        .path
        .parent()
        .filter(|folder| *folder != Path::new(""))
    {
        left.push(Span::styled(format!("  {}", name_of(folder)), theme.muted));
    }
    row(left, vec![Span::styled(letter, style)], width)
}

pub fn letter(kind: Kind, theme: &Theme) -> (&'static str, Style) {
    match kind {
        Kind::Added | Kind::Untracked => ("A", theme.good),
        Kind::Modified => ("M", theme.warn),
        Kind::Deleted => ("D", theme.bad),
        Kind::Renamed => ("R", theme.moved),
        Kind::Copied => ("C", theme.moved),
        Kind::TypeChanged => ("T", theme.warn),
    }
}

fn name_of(path: &Path) -> String {
    printable(path.as_os_str().as_encoded_bytes())
}
