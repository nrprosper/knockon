use std::sync::mpsc::{self, Sender};
use std::thread;

use knockon_git::Repository;

use crate::event::AppEvent;
use crate::work::{Action, Finished, Loaded, Look};

/// Runs Git on background threads, so the interface never waits for it.
pub struct Jobs {
    looks: Vec<Sender<Look>>,
    actions: Sender<Action>,
}

impl Jobs {
    pub fn start(repository: &Repository, events: &Sender<AppEvent>) -> Self {
        let looks = (0..Look::LANES)
            .map(|_| start_looking(repository.clone(), events.clone()))
            .collect();
        Self {
            looks,
            actions: start_acting(repository.clone(), events.clone()),
        }
    }

    pub fn look(&self, look: Look) {
        let _ = self.looks[look.lane()].send(look);
    }

    pub fn act(&self, action: Action) {
        let _ = self.actions.send(action);
    }
}

// Moving quickly through a list asks for many diffs, but only the last one matters.
fn start_looking(repository: Repository, events: Sender<AppEvent>) -> Sender<Look> {
    let (sender, queued) = mpsc::channel::<Look>();
    thread::spawn(move || {
        while let Ok(first) = queued.recv() {
            let look = queued.try_iter().last().unwrap_or(first);
            let loaded = Loaded::from(&repository, look);
            if events.send(AppEvent::Loaded(Box::new(loaded))).is_err() {
                return;
            }
        }
    });
    sender
}

// Actions change the repository, so they run one after the other and none is skipped.
fn start_acting(repository: Repository, events: Sender<AppEvent>) -> Sender<Action> {
    let (sender, queued) = mpsc::channel::<Action>();
    thread::spawn(move || {
        for action in queued {
            let finished = Finished::from(&repository, action);
            if events.send(AppEvent::Finished(finished)).is_err() {
                return;
            }
        }
    });
    sender
}
