use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use gpui_kit::base::async_util::unbounded;
use gpui_kit::component::diff::{DiffAnnotation, DiffFile, DiffLinePosition, DiffSide, DiffState};
use gpui_kit::{AnyWindowHandle, AppContext as _, Context, Entity, Task};

use super::Desk;
use super::edit::Edit;
use crate::findings::{Findings, Row};
use crate::watch::{Engines, Folder, News, Patch, Watch};

/// Whose edits are looked at.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Whose {
    /// Those of a task, by its number.
    Agent(usize),
    Yours,
}

/// The edits in one folder and what they break.
pub struct Side {
    #[cfg(feature = "measure")]
    whose: Whose,
    pub root: PathBuf,
    pub patch: Patch,
    pub diff: Entity<DiffState>,
    pub findings: Findings,
    pub progress: Progress,
    /// A file that isn't edited, opened at one line.
    pub source: Option<Source>,
    /// A file that is being edited, in front of everything else.
    pub edit: Option<Edit>,
    engines: Engines,
    watch: Watch,
    _news: Task<()>,
}

pub struct Source {
    pub row: Row,
    pub diff: Entity<DiffState>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Progress {
    Reading(u32, u32),
    Checking,
    Done(Duration),
    Failed(String),
}

impl Side {
    pub fn new(
        whose: Whose,
        folder: Folder,
        engines: Engines,
        window: AnyWindowHandle,
        cx: &mut Context<Desk>,
    ) -> Self {
        let (sender, news) = unbounded();
        let root = folder.root();
        let watch = Watch::start(folder, engines.clone(), sender);
        let listen = cx.spawn(async move |desk, cx| {
            while let Ok(news) = news.recv().await {
                let has_edits = matches!(news, News::Changed(_));
                let heard = desk.update(cx, |desk, cx| {
                    if let Some(side) = desk.side_mut(whose) {
                        side.hear(news, cx);
                        cx.notify();
                    }
                });
                if heard.is_err() {
                    return;
                }
                if has_edits {
                    let _ = window.update(cx, |_, window, cx| {
                        desk.update(cx, |desk, cx| desk.refresh(whose, window, cx))
                    });
                }
            }
        });
        Self {
            #[cfg(feature = "measure")]
            whose,
            root,
            patch: Patch::default(),
            diff: cx.new(|cx| DiffState::new([], cx)),
            findings: Findings::default(),
            progress: Progress::Reading(0, 0),
            source: None,
            edit: None,
            engines,
            watch,
            _news: listen,
        }
    }

    /// Ends the engine that only this folder needed.
    pub fn stop_engine(&self) {
        self.engines.own.stop();
    }

    pub fn look(&self) {
        self.watch.look();
    }

    pub fn look_afresh(&self) {
        self.watch.look_afresh();
    }

    pub fn is_unsaved(&self) -> bool {
        self.edit.as_ref().is_some_and(|edit| edit.is_unsaved)
    }

    /// The first line on the screen that is still in a file.
    pub fn top_place(&self, cx: &Context<Desk>) -> Option<(String, usize)> {
        let top = self.diff.read(cx).top_visible_line(DiffSide::Modified);
        let top = top.map(|top| (top.path().to_string(), top.line()));
        top.or_else(|| {
            let mut files = self.patch.files.iter();
            Some((files.find_map(DiffFile::modified_path)?.to_string(), 1))
        })
    }

    pub fn is_checked(&self) -> bool {
        matches!(self.progress, Progress::Done(_))
    }

    fn hear(&mut self, news: News, cx: &mut Context<Desk>) {
        #[cfg(feature = "measure")]
        let whose = match self.whose {
            Whose::Agent(_) => "Agent",
            Whose::Yours => "Yours",
        };
        #[cfg(feature = "measure")]
        crate::measure::moment(&match &news {
            News::Reading(..) => format!("{whose} reading"),
            News::Changed(patch) => format!("{whose} changed {}", patch.files.len()),
            News::Checked(_) => format!("{whose} checked"),
            News::Failed(_) => format!("{whose} failed"),
        });
        match news {
            News::Reading(done, total) => self.progress = Progress::Reading(done, total),
            News::Changed(patch) => {
                self.show(&patch, cx);
                self.patch = patch;
                if !matches!(self.progress, Progress::Reading(..)) {
                    self.progress = Progress::Checking;
                }
            }
            News::Checked(checked) => {
                self.findings = Findings::new(&checked.impact, &self.root);
                if let Some(edit) = &self.edit {
                    edit.mark(self.findings.errors(), cx);
                }
                // A long check can end after the next edit, and then another one follows.
                if Arc::ptr_eq(&checked.patch, &self.patch.bytes) {
                    self.progress = Progress::Done(checked.took);
                }
            }
            News::Failed(reason) => self.progress = Progress::Failed(reason),
        }
    }

    /// New files keep the place that is being read.
    fn show(&self, patch: &Patch, cx: &mut Context<Desk>) {
        self.diff.update(cx, |diff, cx| {
            let place = diff.top_visible_line(DiffSide::Modified);
            let folded: Vec<_> = diff
                .files()
                .iter()
                .map(|file| file.path().clone())
                .collect();
            let folded = folded
                .into_iter()
                .filter(|path| diff.is_file_collapsed(path));
            let folded: Vec<_> = folded.collect();
            diff.set_files(patch.files.clone(), cx);
            for path in folded {
                diff.set_file_collapsed(&path, true, cx);
            }
            if let Some(place) = place.filter(|place| place.line() > 1 && diff.has_line(place)) {
                diff.scroll_to_line(place, cx);
            }
        });
    }

    /// Goes to a row in the edits, or opens the file when that line wasn't edited.
    pub fn open(&mut self, row: &Row, cx: &mut Context<Desk>) {
        let position = position(row);
        if self.diff.read(cx).has_line(&position) {
            self.source = None;
            self.diff
                .update(cx, |diff, cx| diff.scroll_to_line(position, cx));
            return;
        }
        let Ok(text) = std::fs::read_to_string(self.root.join(&row.file)) else {
            return;
        };
        let file = DiffFile::unchanged(row.file.clone(), &text);
        let diff = cx.new(|cx| DiffState::new([file], cx));
        diff.update(cx, |diff, cx| diff.scroll_to_line(position, cx));
        self.source = Some(Source {
            row: row.clone(),
            diff,
        });
    }

    /// What broke, to write under the lines where it broke.
    pub fn annotations(&self) -> (Arc<Vec<Row>>, Vec<DiffAnnotation>) {
        let rows: Vec<_> = self.findings.errors().cloned().collect();
        let annotations = rows.iter().enumerate();
        let annotations = annotations
            .map(|(index, row)| DiffAnnotation::line(("broken", index), position(row)))
            .collect();
        (Arc::new(rows), annotations)
    }

    pub fn line_counts(&self) -> (usize, usize) {
        let files = self.patch.files.iter();
        files.fold((0, 0), |(added, removed), file| {
            (added + file.additions(), removed + file.deletions())
        })
    }
}

fn position(row: &Row) -> DiffLinePosition {
    DiffLinePosition::new(row.file.clone(), DiffSide::Modified, row.line)
}
