use std::fs;
use std::os::unix::process::ExitStatusExt;
use std::process::{Child, ExitStatus};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use rustix::io::Errno;
use rustix::process::{Pid, Signal, WaitId, WaitIdOptions, kill_process, waitid};

/// How long a program may take to clean up before it is killed.
const GRACE: Duration = Duration::from_secs(2);
const LOOK_AGAIN: Duration = Duration::from_millis(15);

/// How a program ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Exit {
    Code(i32),
    /// Something else ended it.
    Signal(i32),
}

impl Exit {
    pub fn is_success(self) -> bool {
        self == Self::Code(0)
    }

    fn new(status: ExitStatus) -> Self {
        match (status.code(), status.signal()) {
            (Some(code), _) => Self::Code(code),
            (None, signal) => Self::Signal(signal.unwrap_or_default()),
        }
    }
}

/// A program and everything it started. It leads a session, which is how the rest is found.
pub struct Process {
    leader: Pid,
    state: Mutex<State>,
    has_ended: Condvar,
}

#[derive(Default)]
struct State {
    asked_to_stop: Option<Instant>,
    /// Its number can belong to another program from then on.
    exit: Option<Exit>,
}

impl Process {
    pub fn new(child: &Child) -> Self {
        Self {
            leader: Pid::from_child(child),
            state: Mutex::default(),
            has_ended: Condvar::new(),
        }
    }

    /// Asks everything in the session to stop. What is left after a while is killed.
    pub fn stop(self: &Arc<Self>) {
        let mut state = self.lock();
        if state.exit.is_some() || state.asked_to_stop.is_some() {
            return;
        }
        state.asked_to_stop = Some(Instant::now());
        // Interactive shells ignore the first signal and leave at the second.
        self.send(&[Signal::TERM, Signal::HUP]);
        let process = Arc::clone(self);
        thread::spawn(move || {
            if !process.has_ended_by(Instant::now() + GRACE) {
                let state = process.lock();
                if state.exit.is_none() {
                    process.send(&[Signal::KILL]);
                }
            }
        });
    }

    /// Waits until the program is gone and, when it was stopped, everything it started too.
    pub fn wait(&self, child: &mut Child) -> Exit {
        // It isn't collected yet, so its number can't belong to anything else.
        let options = WaitIdOptions::EXITED | WaitIdOptions::NOWAIT;
        while matches!(waitid(WaitId::Pid(self.leader), options), Err(Errno::INTR)) {}
        loop {
            let mut state = self.lock();
            if let Some(asked) = state.asked_to_stop
                && !self.others().is_empty()
            {
                if asked.elapsed() > GRACE {
                    self.send(&[Signal::KILL]);
                }
                drop(state);
                thread::sleep(LOOK_AGAIN);
                continue;
            }
            let exit = child.wait().map_or(Exit::Code(-1), Exit::new);
            state.exit = Some(exit);
            self.has_ended.notify_all();
            return exit;
        }
    }

    pub fn exit(&self) -> Option<Exit> {
        self.lock().exit
    }

    /// Whether it ended before the deadline.
    pub fn has_ended_by(&self, deadline: Instant) -> bool {
        let left = deadline.saturating_duration_since(Instant::now());
        let is_running = |state: &mut State| state.exit.is_none();
        let waited = self
            .has_ended
            .wait_timeout_while(self.lock(), left, is_running);
        let (state, _) = waited.unwrap_or_else(PoisonError::into_inner);
        state.exit.is_some()
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    // Only called while the leader isn't collected, so the session is still its own.
    fn send(&self, signals: &[Signal]) {
        for process in self.others().into_iter().chain([self.leader]) {
            for signal in signals {
                let _ = kill_process(process, *signal);
            }
        }
    }

    /// What else is alive in the session.
    fn others(&self) -> Vec<Pid> {
        let Ok(processes) = fs::read_dir("/proc") else {
            return Vec::new();
        };
        let numbers = processes.flatten().filter_map(|process| {
            let number: i32 = process.file_name().to_str()?.parse().ok()?;
            let stat = fs::read_to_string(process.path().join("stat")).ok()?;
            let is_ours = session_of(&stat)? == self.leader.as_raw_nonzero().get();
            Pid::from_raw(number).filter(|number| is_ours && *number != self.leader)
        });
        numbers.collect()
    }
}

/// Reads the session from `/proc/N/stat`, or nothing when that process has ended.
fn session_of(stat: &str) -> Option<i32> {
    // The name comes first, and may hold anything.
    let (_, rest) = stat.rsplit_once(')')?;
    let mut fields = rest.split_whitespace();
    let is_running = !matches!(fields.next()?, "Z" | "X");
    fields.nth(2)?.parse().ok().filter(|_| is_running)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_session_whatever_the_program_is_called() {
        assert_eq!(session_of("7 (a) b) S 5 6 42 0"), Some(42));
        assert_eq!(session_of("7 (node) Z 5 6 42 0"), None);
        assert_eq!(session_of(""), None);
    }
}
