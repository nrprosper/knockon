use std::sync::Arc;

use gpui_kit::component::input::{InputEvent, TextareaState};
use gpui_kit::component::message_scroller::MessageScrollerState;
use gpui_kit::{
    AnyView, AppContext as _, Context, Entity, FocusHandle, Subscription, Task as Background,
    Window,
};
use knockon_git::Repository;

use super::frame::Tool;
use super::pane::Pane;
use super::side::{Side, Whose};
use super::task::{Task, make_copy};
use crate::agent::{Modes, Order, Story};
use crate::project::Project;
use crate::theme;
use crate::watch::{Folder, lock};

/// Everything in the window.
pub struct Desk {
    pub(super) project: Project,
    pub(super) branch: String,
    pub(super) yours: Side,
    pub(super) task: Option<Task>,
    pub(super) shown: Whose,
    pub(super) story: Story,
    pub(super) modes: Modes,
    pub(super) scroller: Entity<MessageScrollerState>,
    pub(super) composer: Entity<TextareaState>,
    /// The copy is being made, or a patch is being taken over.
    pub(super) is_working: bool,
    /// Discard was pressed once.
    pub(super) is_sure: bool,
    /// Panels at the side that are closed.
    hidden: Vec<Tool>,
    /// Groups of findings that are folded, by their titles.
    pub(super) folded: Vec<&'static str>,
    /// Keeps the keys working while the text box is hidden.
    pub(super) focus: FocusHandle,
    pub(super) story_pane: AnyView,
    pub(super) changes_pane: AnyView,
    pub(super) findings_pane: AnyView,
    work: Option<Background<()>>,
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
        let repository = Repository::new(project.root.clone());
        let knockon = project.programs.knockon.clone();
        let folder = Folder::Project(repository.clone());
        let work = cx.spawn(async move |desk, cx| {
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
            yours: Side::new(Whose::Yours, folder, knockon, cx),
            task: None,
            shown: Whose::Yours,
            story: Story::default(),
            modes: Modes::default(),
            scroller: cx.new(|cx| MessageScrollerState::new(0, cx)),
            composer,
            is_working: false,
            is_sure: false,
            hidden: Vec::new(),
            folded: Vec::new(),
            focus: cx.focus_handle(),
            story_pane: Pane::view(Self::story_so_far, cx),
            changes_pane: Pane::view(Self::changes, cx),
            findings_pane: Pane::view(Self::findings, cx),
            work: Some(work),
            _composer: listen,
            _quit: cx.on_app_quit(Self::leave),
            _appearance: appearance,
        }
    }

    pub fn story(&self) -> &Story {
        &self.story
    }

    fn leave(&mut self, _: &mut Context<Self>) -> impl Future<Output = ()> + use<> {
        if let Some(task) = self.task.take() {
            task.leave();
        }
        async {}
    }

    pub(super) fn side_mut(&mut self, whose: Whose) -> Option<&mut Side> {
        match whose {
            Whose::Yours => Some(&mut self.yours),
            Whose::Agent => self.task.as_mut().map(|task| &mut task.side),
        }
    }

    pub(super) fn side(&self) -> &Side {
        match (&self.task, self.shown) {
            (Some(task), Whose::Agent) => &task.side,
            _ => &self.yours,
        }
    }

    pub(super) fn show(&mut self, whose: Whose, cx: &mut Context<Self>) {
        if whose == Whose::Yours || self.task.is_some() {
            self.shown = whose;
            cx.notify();
        }
    }

    pub(super) fn send(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let text = self.composer.read(cx).value().trim().to_owned();
        if text.is_empty() || self.story.is_running() || self.is_working {
            return;
        }
        self.composer
            .update(cx, |composer, cx| composer.set_value("", window, cx));
        let touched = self.story.say(text.clone());
        self.redraw(Some(touched), cx);
        self.is_sure = false;
        if let Some(task) = &mut self.task {
            task.taken = None;
            task.order(Order::Say(text));
            return;
        }
        self.is_working = true;
        let project = self.project.clone();
        self.work = Some(cx.spawn(async move |desk, cx| {
            let copy = cx
                .background_spawn(async move { make_copy(&project) })
                .await;
            let _ = desk.update(cx, |desk, cx| {
                desk.is_working = false;
                match copy {
                    Ok(copy) => {
                        #[cfg(feature = "measure")]
                        crate::measure::moment("copied");
                        let mode = desk.modes.current.clone();
                        let task = Task::start(copy, &desk.project, mode, cx);
                        task.order(Order::Say(text));
                        desk.task = Some(task);
                        desk.show(Whose::Agent, cx);
                    }
                    Err(error) => {
                        desk.story.state = Default::default();
                        let touched = desk.story.note(format!("No copy was made: {error}"));
                        desk.redraw(Some(touched), cx);
                    }
                }
            });
        }));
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

    /// Before the first task there is no agent yet, and it starts in the chosen mode.
    pub(super) fn switch(&mut self, mode: &str, cx: &mut Context<Self>) {
        match &self.task {
            Some(task) => task.order(Order::Switch(mode.to_owned())),
            None if !self.is_working => self.modes.current = mode.to_owned(),
            None => {}
        }
        cx.notify();
    }

    pub(super) fn switch_to_next(&mut self, cx: &mut Context<Self>) {
        if let Some(mode) = self.modes.next().map(str::to_owned) {
            self.switch(&mode, cx);
        }
    }

    pub(super) fn stop(&mut self, cx: &mut Context<Self>) {
        if let Some(task) = &mut self.task
            && self.story.is_running()
        {
            task.permissions.clear();
            task.order(Order::Stop);
            cx.notify();
        }
    }

    /// Writes what is on the screen into the project, and nothing else.
    pub(super) fn accept(&mut self, cx: &mut Context<Self>) {
        let Some(task) = &self.task else {
            return;
        };
        let patch = task.side.patch.bytes.clone();
        if patch.is_empty() || self.story.is_running() || self.is_working {
            return;
        }
        let (copy, project) = (task.copy(), Repository::new(self.project.root.clone()));
        let taken = patch.clone();
        self.change_project(Some(taken), cx, move || {
            let mut copy = lock(&copy);
            if copy.patch().map_err(|error| error.to_string())? != **patch {
                return Err("the copy has changed, so look at it again first".to_owned());
            }
            project
                .take_over(&patch)
                .and_then(|()| copy.settle())
                .map_err(|error| error.to_string())
        });
    }

    pub(super) fn undo(&mut self, cx: &mut Context<Self>) {
        let Some(task) = &self.task else {
            return;
        };
        let Some(patch) = task.taken.clone() else {
            return;
        };
        let (copy, project) = (task.copy(), Repository::new(self.project.root.clone()));
        self.change_project(None, cx, move || {
            project
                .take_back(&patch)
                .and_then(|()| lock(&copy).unsettle())
                .map_err(|error| error.to_string())
        });
    }

    fn change_project(
        &mut self,
        taken: Option<Arc<Vec<u8>>>,
        cx: &mut Context<Self>,
        change: impl FnOnce() -> Result<(), String> + Send + 'static,
    ) {
        self.is_working = true;
        cx.notify();
        self.work = Some(cx.spawn(async move |desk, cx| {
            let result = cx.background_spawn(async move { change() }).await;
            let _ = desk.update(cx, |desk, cx| {
                desk.is_working = false;
                match result {
                    Ok(()) => {
                        if let Some(task) = &mut desk.task {
                            task.taken = taken;
                        }
                        cx.notify();
                    }
                    Err(reason) => {
                        let touched = desk.story.note(format!("Nothing was written: {reason}"));
                        desk.redraw(Some(touched), cx);
                    }
                }
            });
        }));
    }

    /// Asks once more, because the work of the agent is gone after this.
    pub(super) fn discard(&mut self, cx: &mut Context<Self>) {
        cx.notify();
        if !std::mem::replace(&mut self.is_sure, true) {
            return;
        }
        self.is_sure = false;
        self.shown = Whose::Yours;
        self.story = Story::default();
        self.scroller
            .update(cx, |scroller, cx| scroller.reset(0, cx));
        if let Some(task) = self.task.take() {
            cx.defer(|_| task.throw_away());
        }
    }
}
