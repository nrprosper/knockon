use std::collections::VecDeque;
use std::io;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use agent_client_protocol::AcpAgentConfig;
use gpui_kit::base::async_util::{Sender, unbounded};
use gpui_kit::{AppContext as _, Context, Task as Background};
use knockon_git::{Copy, Repository};

use super::Desk;
use super::frame::Tool;
use super::side::{Side, Whose};
use crate::agent::{self, Event, Order, Permission, Setup, Touched};
use crate::project::Project;
use crate::watch::{Folder, lock};

/// An agent at work in its own copy of the project.
pub struct Task {
    pub side: Side,
    pub name: Option<String>,
    pub permissions: VecDeque<Permission>,
    /// What was taken over last, for as long as it can be undone.
    pub taken: Option<Arc<Vec<u8>>>,
    copy: Arc<Mutex<Copy>>,
    orders: Sender<Order>,
    _agent: Background<()>,
    _events: Background<()>,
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
    pub fn start(copy: Copy, project: &Project, mode: String, cx: &mut Context<Desk>) -> Self {
        let root: PathBuf = copy.root().to_owned();
        let copy = Arc::new(Mutex::new(copy));
        let programs = &project.programs;
        let folder = Folder::Copy(copy.clone());
        let side = Side::new(Whose::Agent, folder, programs.knockon.clone(), cx);

        let mut agent = AcpAgentConfig::new(&programs.agent);
        if let Some(claude) = &programs.claude {
            agent = agent.env("CLAUDE_CODE_EXECUTABLE", claude.to_string_lossy());
        }
        let setup = Setup {
            agent,
            copy: root,
            knockon: programs.knockon.clone(),
            mode,
        };
        let (orders, to_do) = unbounded();
        let (events, heard) = unbounded();
        let agent = cx.background_spawn(agent::run(setup, to_do, events));
        let listen = cx.spawn(async move |desk, cx| {
            while let Ok(event) = heard.recv().await {
                if desk.update(cx, |desk, cx| desk.hear(event, cx)).is_err() {
                    return;
                }
            }
        });
        Self {
            side,
            name: None,
            permissions: VecDeque::new(),
            taken: None,
            copy,
            orders,
            _agent: agent,
            _events: listen,
        }
    }

    pub fn order(&self, order: Order) {
        let _ = self.orders.try_send(order);
    }

    /// Ends the engine and deletes the copy with everything in it.
    pub fn throw_away(self) {
        self.side.stop_engine();
        let copy = lock(&self.copy).clone();
        drop(self);
        if let Err(error) = copy.delete() {
            eprintln!("knockon: the copy is still there: {error}");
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

    pub fn copy(&self) -> Arc<Mutex<Copy>> {
        self.copy.clone()
    }
}

impl Desk {
    fn hear(&mut self, event: Event, cx: &mut Context<Self>) {
        let touched = match event {
            Event::Ready { name } => {
                if let Some(task) = &mut self.task {
                    task.name = Some(name);
                }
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
            Event::Update(update) => self.story.update(*update),
            Event::Asks(permission) => {
                self.reveal(Tool::Claude);
                if let Some(task) = &mut self.task {
                    task.permissions.push_back(permission);
                }
                None
            }
            Event::Finished(reason) => {
                if let Some(task) = &mut self.task {
                    task.permissions.clear();
                }
                self.story.finish(reason)
            }
            Event::Ended(reason) => {
                self.story.state = agent::State::Idle;
                let reason = reason.map(|reason| format!("The agent stopped: {reason}"));
                reason.map(|reason| self.story.note(reason))
            }
        };
        self.redraw(touched, cx);
    }

    pub fn redraw(&mut self, touched: Option<Touched>, cx: &mut Context<Self>) {
        self.scroller.update(cx, |scroller, cx| match touched {
            Some(Touched::Added) => drop(scroller.append(1, cx)),
            Some(Touched::Grew(index)) => drop(scroller.remeasure_items(index..index + 1, cx)),
            None => {}
        });
        cx.notify();
    }
}
