//! What moves between the project and the copies: accepting, undoing and catching up.

use std::path::PathBuf;
use std::sync::Arc;

use gpui_kit::{AppContext as _, Context, Window};
use knockon_git::{Conflicts, Copy, GitError, Repository};

use super::Desk;
use super::task::Task;
use crate::watch::lock;

enum Refusal {
    /// The project changed the same lines of these files.
    Clash(Vec<PathBuf>),
    Other(String),
}

impl From<GitError> for Refusal {
    fn from(error: GitError) -> Self {
        Self::Other(error.to_string())
    }
}

/// What can be undone now, if anything.
type Taken = Option<Arc<Vec<u8>>>;

impl Desk {
    /// Writes what is on the screen into the project, and nothing else.
    pub(super) fn accept(&mut self, cx: &mut Context<Self>) {
        let task = self.task();
        let Some(side) = task.side().filter(|_| task.is_idle()) else {
            return;
        };
        let shown = side.patch.bytes.clone();
        if shown.is_empty() || self.task().is_unsaved() && !self.put_away(cx) {
            return;
        }
        self.change_project(cx, move |copy, project| {
            if copy.patch()? != *shown {
                let reason = "the copy has changed, so look at it again first";
                return Err(Refusal::Other(reason.to_owned()));
            }
            // The user may have edited the project since, also close to these lines.
            let clashes = copy.catch_up(Conflicts::Refuse)?;
            if !clashes.is_empty() {
                return Err(Refusal::Clash(clashes));
            }
            let patch = copy.patch()?;
            if !patch.is_empty() {
                project.take_over(&patch)?;
            }
            copy.start_from_project()?;
            Ok(Some(Arc::new(patch)))
        });
    }

    pub(super) fn undo(&mut self, cx: &mut Context<Self>) {
        let task = self.task();
        let Some(patch) = task.taken.clone().filter(|_| task.is_idle()) else {
            return;
        };
        self.change_project(cx, move |copy, project| {
            copy.catch_up(Conflicts::Refuse)?;
            project.take_back(&patch)?;
            copy.start_from_project()?;
            Ok(None)
        });
    }

    /// Two tasks never write into the project at the same time.
    fn change_project(
        &mut self,
        cx: &mut Context<Self>,
        change: impl FnOnce(&mut Copy, &Repository) -> Result<Taken, Refusal> + Send + 'static,
    ) {
        let id = self.task().id;
        let project = Repository::new(self.project.root.clone());
        if self.is_writing {
            return;
        }
        self.is_writing = true;
        let done = move |desk: &mut Self, result, cx: &mut Context<Self>| {
            desk.is_writing = false;
            let Some(task) = desk.find_mut(id) else {
                return;
            };
            match result {
                Ok(taken) => {
                    task.taken = taken;
                    task.clashes.clear();
                    task.look_afresh();
                    desk.others_are_behind(id, cx);
                }
                Err(Refusal::Clash(files)) => {
                    let names = in_words(&files);
                    task.clashes = files;
                    let why = "your project changed the same lines";
                    task.note(format!("Nothing was written: {why} in {names}"), cx);
                }
                Err(Refusal::Other(reason)) => {
                    task.note(format!("Nothing was written: {reason}"), cx);
                }
            }
        };
        self.in_copy(id, cx, move |copy| change(copy, &project), done);
    }

    fn others_are_behind(&mut self, id: usize, cx: &mut Context<Self>) {
        let others = self.tasks.iter_mut();
        let others = others.filter(|task| task.id != id && task.work.is_some());
        let mut behind = Vec::new();
        for task in others {
            task.is_behind = true;
            behind.push(task.id);
        }
        for id in behind {
            self.catch_up_if_behind(id, cx);
        }
    }

    /// Brings the project's news into a copy, as soon as its agent is done.
    pub(super) fn catch_up_if_behind(&mut self, id: usize, cx: &mut Context<Self>) {
        let is_due = |task: &&mut Task| task.is_behind && task.is_idle() && task.work.is_some();
        if self.find_mut(id).as_ref().is_some_and(is_due) {
            self.catch_up(id, None, cx);
        }
    }

    /// Brings the project's news into a copy, and then goes on with the next message.
    pub(super) fn catch_up(&mut self, id: usize, next: Option<String>, cx: &mut Context<Self>) {
        if let Some(task) = self.find_mut(id) {
            task.is_behind = false;
        }
        let change = |copy: &mut Copy| {
            copy.gather()?;
            let before = copy.start().to_owned();
            let clashes = copy.catch_up(Conflicts::Refuse)?;
            Ok::<_, GitError>((clashes, copy.start() != before))
        };
        self.in_copy(id, cx, change, move |desk, result, cx| {
            let Some(task) = desk.find_mut(id) else {
                return;
            };
            match result {
                Ok((clashes, has_changed)) => {
                    if !clashes.is_empty() && clashes != task.clashes {
                        let names = in_words(&clashes);
                        let what = "Your project changed the same lines as this task";
                        task.note(format!("{what} in {names}"), cx);
                    }
                    task.clashes = clashes;
                    if has_changed {
                        task.look_afresh();
                    }
                }
                Err(error) => {
                    let what = "The copy doesn't have your latest edits";
                    task.note(format!("{what}: {error}"), cx);
                }
            }
            if let Some(text) = next {
                desk.say(id, text, cx);
            }
        });
    }

    /// Writes both versions into the copy, and asks the agent to make one of them.
    pub(super) fn merge(&mut self, cx: &mut Context<Self>) {
        let task = self.task();
        if task.clashes.is_empty() || !task.is_idle() {
            return;
        }
        let id = task.id;
        let change = |copy: &mut Copy| {
            copy.gather()?;
            copy.catch_up(Conflicts::Mark)
        };
        self.in_copy(id, cx, change, move |desk, result, cx| {
            let Some(task) = desk.find_mut(id) else {
                return;
            };
            match result {
                Ok(files) => {
                    task.clashes.clear();
                    task.look_afresh();
                    if files.is_empty() {
                        return;
                    }
                    let text = format!(
                        "My project changed the same lines as you. Both versions are now in {}, \
                         between conflict marks. Keep what each of them is for, and remove the marks.",
                        in_words(&files)
                    );
                    let touched = task.story.say(text.clone());
                    task.redraw(Some(touched), cx);
                    desk.say(id, text, cx);
                }
                Err(error) => task.note(format!("Nothing was merged: {error}"), cx),
            }
        });
    }

    /// Asks once more, because the work of the agent is gone after this.
    pub(super) fn discard(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        cx.notify();
        let task = self.task_mut();
        if !task.is_idle() || !std::mem::replace(&mut task.is_sure, true) {
            return;
        }
        let id = task.id;
        self.remove(id, window, cx);
    }

    /// Changes a copy away from the thread that draws. The task is busy meanwhile.
    fn in_copy<T: Send + 'static>(
        &mut self,
        id: usize,
        cx: &mut Context<Self>,
        change: impl FnOnce(&mut Copy) -> T + Send + 'static,
        done: impl FnOnce(&mut Self, T, &mut Context<Self>) + 'static,
    ) {
        let Some(task) = self.find_mut(id) else {
            return;
        };
        let Some(copy) = task.copy() else {
            return;
        };
        task.is_working = true;
        let work = cx.background_spawn(async move { change(&mut lock::<Copy>(&copy)) });
        task.running = Some(cx.spawn(async move |desk, cx| {
            let result = work.await;
            let _ = desk.update(cx, |desk, cx| {
                if let Some(task) = desk.find_mut(id) {
                    task.is_working = false;
                }
                done(desk, result, cx);
                desk.catch_up_if_behind(id, cx);
                cx.notify();
            });
        }));
        cx.notify();
    }
}

impl Task {
    fn look_afresh(&self) {
        if let Some(side) = self.side() {
            side.look_afresh();
        }
    }
}

fn in_words(files: &[PathBuf]) -> String {
    let names = files.iter().map(|file| file.display().to_string());
    match names.collect::<Vec<_>>().as_slice() {
        [] => String::new(),
        [one] => one.clone(),
        [first, others @ ..] => format!("{first} and {} more", others.len()),
    }
}
