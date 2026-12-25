use std::io;

use gpui_kit::component::input::{InputEvent, TextareaState};
use gpui_kit::{
    AnyView, AnyWindowHandle, AppContext as _, Context, Entity, FocusHandle, Subscription,
    Task as Background, Window,
};
use knockon_git::{Copy, Repository};

use super::frame::Tool;
use super::pane::Pane;
use super::side::{Side, Whose};
use super::task::{Task, Work, make_copy};
use crate::agent::{Modes, Order, State, Story};
use crate::project::{Engine, Project};
use crate::theme;
use crate::watch::{Engines, Folder};

/// Everything in the window.
pub struct Desk {
    pub(super) project: Project,
    pub(super) branch: String,
    pub(super) engines: Engines,
    pub(super) yours: Side,
    /// Never empty. The one in the panel is at `current`.
    pub(super) tasks: Vec<Task>,
    pub(super) current: usize,
    last_id: usize,
    pub(super) shown: Whose,
    pub(super) composer: Entity<TextareaState>,
    /// A patch is on its way into the project or out of it.
    pub(super) is_writing: bool,
    /// Why a file could not be opened.
    pub(super) trouble: Option<String>,
    pub(super) window: AnyWindowHandle,
    /// Panels at the side that are closed.
    hidden: Vec<Tool>,
    /// Groups of findings that are folded, by their titles.
    pub(super) folded: Vec<&'static str>,
    /// Keeps the keys working while the text box is hidden.
    pub(super) focus: FocusHandle,
    pub(super) story_pane: AnyView,
    pub(super) changes_pane: AnyView,
    pub(super) findings_pane: AnyView,
    _branch: Background<()>,
    _composer: Subscription,
    _quit: Subscription,
    _appearance: Subscription,
}

impl Desk {
    pub fn new(project: Project, window: &mut Window, cx: &mut Context<Self>) -> Self {
        window.set_window_title(&project.name());
        #[cfg(feature = "measure")]
        window.on_next_frame(|_, _| crate::measure::moment("first frame"));
        // The system only tells once there is a window whether it is dark.
        theme::follow_system(Some(window), cx);
        let appearance = cx.observe_window_appearance(window, |_, window, cx| {
            theme::follow_system(Some(window), cx);
        });
        let composer = cx.new(|cx| {
            TextareaState::new(window, cx)
                .auto_grow(2, 10)
                .submit_on_enter(true)
                .placeholder("What should change?")
        });
        let listen = cx.subscribe_in(&composer, window, |desk, _, event, window, cx| {
            if matches!(event, InputEvent::PressEnter { shift: false, .. }) {
                desk.send(window, cx);
            }
        });
        composer.update(cx, |composer, cx| composer.focus(window, cx));
        let desk = cx.weak_entity();
        window.on_window_should_close(cx, move |window, cx| {
            let unsaved = desk.update(cx, |desk, cx| desk.show_unsaved(window, cx));
            !unsaved.unwrap_or(false)
        });
        let repository = Repository::new(project.root.clone());
        let engines = Engines {
            knockon: project.programs.knockon.clone(),
            shared: Engine::default(),
            own: Engine::default(),
        };
        let folder = Folder::Project(repository.clone());
        let branch = cx.spawn(async move |desk, cx| {
            let status = cx
                .background_spawn(async move { repository.status() })
                .await;
            let _ = desk.update(cx, |desk, cx| {
                desk.branch = status.map_or_else(
                    |_| String::new(),
                    |status| status.head.branch.unwrap_or_default(),
                );
                cx.notify();
            });
        });
        Self {
            project,
            branch: String::new(),
            yours: Side::new(
                Whose::Yours,
                folder,
                engines.clone(),
                window.window_handle(),
                cx,
            ),
            engines,
            tasks: vec![Task::new(0, Modes::default(), cx)],
            current: 0,
            last_id: 0,
            shown: Whose::Yours,
            composer,
            is_writing: false,
            trouble: None,
            window: window.window_handle(),
            hidden: Vec::new(),
            folded: Vec::new(),
            focus: cx.focus_handle(),
            story_pane: Pane::view(Self::story_so_far, cx),
            changes_pane: Pane::view(Self::changes, cx),
            findings_pane: Pane::view(Self::findings, cx),
            _branch: branch,
            _composer: listen,
            _quit: cx.on_app_quit(Self::leave),
            _appearance: appearance,
        }
    }

    pub fn story(&self) -> &Story {
        &self.task().story
    }

    fn leave(&mut self, _: &mut Context<Self>) -> impl Future<Output = ()> + use<> {
        for work in self.tasks.drain(..).filter_map(|task| task.work) {
            work.leave();
        }
        async {}
    }

    pub(super) fn task(&self) -> &Task {
        &self.tasks[self.current]
    }

    pub(super) fn task_mut(&mut self) -> &mut Task {
        &mut self.tasks[self.current]
    }

    pub(super) fn find_mut(&mut self, id: usize) -> Option<&mut Task> {
        self.tasks.iter_mut().find(|task| task.id == id)
    }

    pub(super) fn side_mut(&mut self, whose: Whose) -> Option<&mut Side> {
        match whose {
            Whose::Yours => Some(&mut self.yours),
            Whose::Agent(id) => Some(&mut self.find_mut(id)?.work.as_mut()?.side),
        }
    }

    pub(super) fn side(&self) -> &Side {
        match self.shown {
            Whose::Yours => &self.yours,
            Whose::Agent(_) => self.task().side().unwrap_or(&self.yours),
        }
    }

    pub(super) fn show(&mut self, whose: Whose, cx: &mut Context<Self>) {
        if self.side_mut(whose).is_some() {
            self.shown = whose;
            cx.notify();
        }
    }

    /// Goes to a task, with its edits and what was written to it but not sent.
    pub(super) fn go_to(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        if index >= self.tasks.len() {
            return;
        }
        let draft = self.composer.read(cx).value().to_string();
        self.task_mut().draft = draft;
        self.task_mut().is_sure = false;
        self.current = index;
        self.show_current(window, cx);
    }

    fn show_current(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let draft = std::mem::take(&mut self.task_mut().draft);
        self.composer.update(cx, |composer, cx| {
            composer.set_value(draft, window, cx);
            composer.focus(window, cx);
        });
        self.reveal(Tool::Claude);
        let id = self.task().id;
        self.shown = match self.task().work {
            Some(_) => Whose::Agent(id),
            None => Whose::Yours,
        };
        cx.notify();
    }

    pub(super) fn go_round(&mut self, step: usize, window: &mut Window, cx: &mut Context<Self>) {
        let next = (self.current + step) % self.tasks.len();
        self.go_to(next, window, cx);
    }

    /// Goes to the task that nobody has written to yet, or makes one.
    pub(super) fn add_task(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let mut tasks = self.tasks.iter();
        let unused = tasks.position(|task| task.story.entries.is_empty());
        let index = unused.unwrap_or_else(|| {
            let task = self.new_task(cx);
            self.tasks.push(task);
            self.tasks.len() - 1
        });
        self.go_to(index, window, cx);
    }

    /// It starts in the mode that was chosen last.
    fn new_task(&mut self, cx: &mut Context<Self>) -> Task {
        self.last_id += 1;
        let modes = self.tasks.get(self.current).map(|task| task.modes.clone());
        Task::new(self.last_id, modes.unwrap_or_default(), cx)
    }

    /// Takes a task away with its agent and its copy.
    pub(super) fn remove(&mut self, id: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(index) = self.tasks.iter().position(|task| task.id == id) else {
            return;
        };
        if !self.tasks[index].is_idle() {
            return;
        }
        if self.tasks.len() == 1 {
            let task = self.new_task(cx);
            self.tasks.push(task);
        }
        let was_shown = index == self.current;
        let task = self.tasks.remove(index);
        if index < self.current || self.current == self.tasks.len() {
            self.current -= 1;
        }
        if was_shown {
            self.show_current(window, cx);
        }
        if let Some(work) = task.work {
            // Its views are still being drawn from until this is over.
            cx.defer(move |cx| {
                let delete = work.throw_away();
                cx.background_spawn(async move { delete() }).detach();
            });
        }
        cx.notify();
    }

    pub(super) fn send(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let text = self.composer.read(cx).value().trim().to_owned();
        if text.is_empty() || !self.task().is_idle() {
            return;
        }
        self.composer
            .update(cx, |composer, cx| composer.set_value("", window, cx));
        let task = self.task_mut();
        let id = task.id;
        let touched = task.story.say(text.clone());
        task.redraw(Some(touched), cx);
        task.is_sure = false;
        task.taken = None;
        if task.work.is_some() {
            self.catch_up(id, Some(text), cx);
        } else {
            self.begin(id, text, cx);
        }
    }

    /// Makes the copy of a task and lets an agent start there.
    fn begin(&mut self, id: usize, text: String, cx: &mut Context<Self>) {
        let project = self.project.clone();
        let Some(task) = self.find_mut(id) else {
            return;
        };
        task.is_working = true;
        task.running = Some(cx.spawn(async move |desk, cx| {
            let copy = cx
                .background_spawn(async move { make_copy(&project) })
                .await;
            let _ = desk.update(cx, |desk, cx| {
                #[cfg(feature = "measure")]
                crate::measure::moment("copied");
                desk.start_work(id, copy, text, cx);
            });
        }));
    }

    fn start_work(
        &mut self,
        id: usize,
        copy: io::Result<Copy>,
        text: String,
        cx: &mut Context<Self>,
    ) {
        let Some(mode) = self.find_mut(id).map(|task| {
            task.is_working = false;
            task.modes.current.clone()
        }) else {
            return;
        };
        let work = copy.map(|copy| Work::start(id, copy, self, mode, cx));
        let is_shown = self.task().id == id;
        let Some(task) = self.find_mut(id) else {
            return;
        };
        match work {
            Ok(work) => {
                task.work = Some(work);
                task.order(Order::Say(text));
                if is_shown {
                    self.show(Whose::Agent(id), cx);
                }
            }
            Err(error) => {
                task.story.state = State::Idle;
                task.note(format!("No copy was made: {error}"), cx);
            }
        }
    }

    /// Hands a message to the agent of a task, or to a new one when that is gone.
    pub(super) fn say(&mut self, id: usize, text: String, cx: &mut Context<Self>) {
        let project = self.project.clone();
        let Some(task) = self.find_mut(id) else {
            return;
        };
        let mode = task.modes.current.clone();
        let Some(work) = &mut task.work else {
            return;
        };
        if work.is_over() {
            work.hire_again(id, &project, mode, cx);
            task.note("This is another agent, which only knows the files", cx);
        }
        task.order(Order::Say(text));
    }

    pub(super) fn is_open(&self, tool: Tool) -> bool {
        !self.hidden.contains(&tool)
    }

    pub(super) fn toggle(&mut self, tool: Tool, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_open(tool) {
            self.hidden.push(tool);
        } else {
            self.hidden.retain(|hidden| *hidden != tool);
        }
        if tool == Tool::Claude {
            match self.is_open(tool) {
                true => self.composer.update(cx, |text, cx| text.focus(window, cx)),
                false => self.focus.focus(window, cx),
            }
        }
        cx.notify();
    }

    /// A question that nobody sees would never be answered.
    pub(super) fn reveal(&mut self, tool: Tool) {
        self.hidden.retain(|hidden| *hidden != tool);
    }

    /// Before the first message there is no agent yet, and it starts in the chosen mode.
    pub(super) fn switch(&mut self, mode: &str, cx: &mut Context<Self>) {
        let task = self.task_mut();
        let is_there = task.work.as_ref().is_some_and(|work| !work.is_over());
        if is_there {
            task.order(Order::Switch(mode.to_owned()));
        } else if !task.is_working {
            task.modes.current = mode.to_owned();
        }
        cx.notify();
    }

    pub(super) fn switch_to_next(&mut self, cx: &mut Context<Self>) {
        if let Some(mode) = self.task().modes.next().map(str::to_owned) {
            self.switch(&mode, cx);
        }
    }

    pub(super) fn stop(&mut self, cx: &mut Context<Self>) {
        let task = self.task_mut();
        if task.work.is_some() && task.story.is_running() {
            task.permissions.clear();
            task.order(Order::Stop);
            cx.notify();
        }
    }
}
