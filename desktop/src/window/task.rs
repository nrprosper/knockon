use std::collections::VecDeque;
use std::io;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use agent_client_protocol::AcpAgentConfig;
use agent_client_protocol::v1::schema::SessionUpdate;
use gpui_kit::base::async_util::{Sender, unbounded};
use gpui_kit::component::message_scroller::MessageScrollerState;
use gpui_kit::{AppContext as _, Context, Entity, Task as Background};
use knockon_git::{Copy, Repository};

use super::Desk;
use super::frame::Tool;
use super::side::{Side, Whose};
use crate::agent::{self, Entry, Event, Modes, Order, Permission, Setup, Story, Touched};
use crate::project::{Engine, Project};
use crate::watch::{Engines, Folder, lock};

/// Something that an agent was asked to do, or will be.
pub struct Task {
    pub id: usize,
    pub story: Story,
    pub modes: Modes,
    pub scroller: Entity<MessageScrollerState>,
    /// What stands in the text box while another task is shown.
    pub draft: String,
    pub name: Option<String>,
    pub permissions: VecDeque<Permission>,
    /// The copy is being made or changed, or the project is.
    pub is_working: bool,
    /// Discard was pressed once.
    pub is_sure: bool,
    /// What was taken over last, for as long as it can be undone.
    pub taken: Option<Arc<Vec<u8>>>,
    /// The project changed, and the copy doesn't have that yet.
    pub is_behind: bool,
    /// Files where the project changed the same lines.
    pub clashes: Vec<PathBuf>,
    /// Nothing before the first message.
    pub work: Option<Work>,
    pub running: Option<Background<()>>,
}

/// An agent at work in its own copy of the project.
pub struct Work {
    pub side: Side,
    copy: Arc<Mutex<Copy>>,
    orders: Sender<Order>,
    _agent: Background<()>,
    _events: Background<()>,
}

/// How a task is doing, in the order in which it matters.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Doing {
    New,
    Asks,
    Works,
    Clashes,
    Accepted,
    /// It changed nothing.
    Quiet,
    Unchecked,
    Breaks(usize),
    BreaksNothing,
}

/// Makes a copy. Takes a moment on a large project, so never on the thread that draws.
pub fn make_copy(project: &Project) -> io::Result<Copy> {
    let folder = project.new_copy()?;
    let repository = Repository::new(project.root.clone());
    repository
        .copy_to(&folder)
        .map_err(|error| io::Error::other(error.to_string()))
}

impl Task {
    pub fn new(id: usize, modes: Modes, cx: &mut Context<Desk>) -> Self {
        Self {
            id,
            story: Story::default(),
            modes,
            scroller: cx.new(|cx| MessageScrollerState::new(0, cx)),
            draft: String::new(),
            name: None,
            permissions: VecDeque::new(),
            is_working: false,
            is_sure: false,
            taken: None,
            is_behind: false,
            clashes: Vec::new(),
            work: None,
            running: None,
        }
    }

    /// The first thing that was asked for.
    pub fn title(&self) -> &str {
        let said = self.story.entries.iter().find_map(|entry| match entry {
            Entry::You(text) => text.lines().next(),
            _ => None,
        });
        said.unwrap_or("New task")
    }

    pub fn doing(&self) -> Doing {
        let side = self.side();
        match side {
            _ if !self.permissions.is_empty() => Doing::Asks,
            _ if self.story.is_running() || self.is_working => Doing::Works,
            None => Doing::New,
            Some(_) if !self.clashes.is_empty() => Doing::Clashes,
            Some(_) if self.is_taken() => Doing::Accepted,
            Some(side) if side.patch.files.is_empty() => Doing::Quiet,
            Some(side) if !side.is_checked() => Doing::Unchecked,
            Some(side) if side.findings.broken > 0 => Doing::Breaks(side.findings.broken),
            Some(_) => Doing::BreaksNothing,
        }
    }

    /// The last work was taken over, and nothing was done since.
    pub fn is_taken(&self) -> bool {
        let is_empty = |side: &Side| side.patch.files.is_empty();
        self.taken.is_some() && self.side().is_some_and(is_empty)
    }

    /// Neither the agent nor knockon itself changes the copy now.
    pub fn is_idle(&self) -> bool {
        !self.story.is_running() && !self.is_working
    }

    /// Nothing would be lost without it.
    pub fn is_empty(&self) -> bool {
        let is_empty = |side: &Side| side.patch.files.is_empty() && !side.is_unsaved();
        self.is_idle() && self.side().is_none_or(is_empty)
    }

    pub fn is_unsaved(&self) -> bool {
        self.side().is_some_and(Side::is_unsaved)
    }

    pub fn side(&self) -> Option<&Side> {
        self.work.as_ref().map(|work| &work.side)
    }

    pub fn order(&self, order: Order) {
        if let Some(work) = &self.work {
            let _ = work.orders.try_send(order);
        }
    }

    pub fn copy(&self) -> Option<Arc<Mutex<Copy>>> {
        self.work.as_ref().map(|work| work.copy.clone())
    }

    pub fn redraw(&mut self, touched: Option<Touched>, cx: &mut Context<Desk>) {
        self.scroller.update(cx, |scroller, cx| match touched {
            Some(Touched::Added) => drop(scroller.append(1, cx)),
            Some(Touched::Grew(index)) => drop(scroller.remeasure_items(index..index + 1, cx)),
            None => {}
        });
        cx.notify();
    }

    pub fn note(&mut self, text: impl Into<String>, cx: &mut Context<Desk>) {
        let touched = self.story.note(text);
        self.redraw(Some(touched), cx);
    }

    fn hear(&mut self, event: Event, cx: &mut Context<Desk>) {
        let touched = match event {
            Event::Ready { name } => {
                self.name = Some(name);
                None
            }
            Event::Modes(modes) => {
                self.modes = modes;
                None
            }
            Event::Switched(mode) => {
                self.modes.current = mode;
                None
            }
            Event::NotSwitched(reason) => {
                let stays = format!("Still in {}: {reason}", self.modes.name());
                Some(self.story.note(stays))
            }
            Event::Update(update) => {
                let is_step = matches!(*update, SessionUpdate::ToolCallUpdate(_));
                if let Some(side) = self.side().filter(|_| is_step) {
                    side.look();
                }
                self.story.update(*update)
            }
            Event::Asks(permission) => {
                self.permissions.push_back(permission);
                None
            }
            Event::Finished(reason) => {
                self.permissions.clear();
                if let Some(side) = self.side() {
                    side.look();
                }
                self.story.finish(reason)
            }
            Event::Ended(reason) => {
                self.permissions.clear();
                self.name = None;
                if let Some(work) = &mut self.work {
                    work.orders.close();
                }
                self.story.state = agent::State::Idle;
                let reason = reason.map(|reason| format!("The agent stopped: {reason}"));
                reason.map(|reason| self.story.note(reason))
            }
        };
        self.redraw(touched, cx);
    }
}

impl Work {
    pub fn start(id: usize, copy: Copy, desk: &Desk, mode: String, cx: &mut Context<Desk>) -> Self {
        let copy = Arc::new(Mutex::new(copy));
        let engines = Engines {
            own: Engine::default(),
            ..desk.engines.clone()
        };
        let folder = Folder::Copy(copy.clone());
        let side = Side::new(Whose::Agent(id), folder, engines, desk.window, cx);
        let (orders, agent, listen) = hire(id, side.root.clone(), &desk.project, mode, cx);
        Self {
            side,
            copy,
            orders,
            _agent: agent,
            _events: listen,
        }
    }

    /// Whether the agent is gone, and with it what it knew.
    pub fn is_over(&self) -> bool {
        self.orders.is_closed()
    }

    /// Lets another agent go on in the same copy.
    pub fn hire_again(
        &mut self,
        id: usize,
        project: &Project,
        mode: String,
        cx: &mut Context<Desk>,
    ) {
        let hired = hire(id, self.side.root.clone(), project, mode, cx);
        (self.orders, self._agent, self._events) = hired;
    }

    /// Ends the agent. What is returned deletes the copy with everything in it, which takes a while.
    pub fn throw_away(self) -> impl FnOnce() + Send + 'static {
        self.side.stop_engine();
        let copy = self.copy.clone();
        drop(self);
        move || {
            let copy = lock(&copy).clone();
            if let Err(error) = copy.delete() {
                eprintln!("knockon: the copy is still there: {error}");
            }
        }
    }

    /// Work that nobody has accepted stays where it is. Only a copy without any goes away.
    pub fn leave(self) {
        self.side.stop_engine();
        let folder = Folder::Copy(self.copy.clone());
        let copy = lock(&self.copy).clone();
        drop(self);
        // What the window shows can be older than what the agent wrote last.
        if folder.patch().is_ok_and(|patch| patch.is_empty()) {
            let _ = copy.delete();
        }
    }
}

type Hired = (Sender<Order>, Background<()>, Background<()>);

fn hire(
    id: usize,
    copy: PathBuf,
    project: &Project,
    mode: String,
    cx: &mut Context<Desk>,
) -> Hired {
    let programs = &project.programs;
    let mut agent = AcpAgentConfig::new(&programs.agent);
    if let Some(claude) = &programs.claude {
        agent = agent.env("CLAUDE_CODE_EXECUTABLE", claude.to_string_lossy());
    }
    let setup = Setup {
        agent,
        copy,
        project: project.root.clone(),
        knockon: programs.knockon.clone(),
        mode,
    };
    let (orders, to_do) = unbounded();
    let (events, heard) = unbounded();
    let agent = cx.background_spawn(agent::run(setup, to_do, events));
    let listen = cx.spawn(async move |desk, cx| {
        while let Ok(event) = heard.recv().await {
            if desk
                .update(cx, |desk, cx| desk.hear(id, event, cx))
                .is_err()
            {
                return;
            }
        }
    });
    (orders, agent, listen)
}

impl Desk {
    fn hear(&mut self, id: usize, event: Event, cx: &mut Context<Self>) {
        let is_question = matches!(event, Event::Asks(_));
        let is_finished = matches!(event, Event::Finished(_) | Event::Ended(_));
        let Some(task) = self.find_mut(id) else {
            return;
        };
        task.hear(event, cx);
        if is_question {
            self.reveal(Tool::Claude);
        }
        if is_finished {
            self.catch_up_if_behind(id, cx);
        }
    }
}
