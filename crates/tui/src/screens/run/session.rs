use std::path::{Path, PathBuf};

use knockon_run::{Exit, Place, Program, Scroll, Terminal, find_places};

use crate::widgets::Mark;

/// A program that was started, with what it printed.
#[derive(Debug)]
pub struct Session {
    pub id: u64,
    pub program: Program,
    /// Nothing until it has started.
    pub terminal: Option<Terminal>,
    pub state: State,
    pub started: i64,
    /// Stays on screen beside the others.
    pub is_kept: bool,
    pub is_asked_to_stop: bool,
    /// Starts again as soon as it has ended.
    pub runs_again: bool,
    found: Option<Place>,
    /// Typed before the terminal was there.
    early: Vec<u8>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum State {
    Running,
    /// Holds how many seconds it took.
    Ended(Exit, i64),
    Failed(String),
}

impl Session {
    pub fn new(id: u64, program: Program, started: i64) -> Self {
        Self {
            id,
            program,
            terminal: None,
            state: State::Running,
            started,
            is_kept: false,
            is_asked_to_stop: false,
            runs_again: false,
            found: None,
            early: Vec::new(),
        }
    }

    pub fn attach(&mut self, terminal: Terminal) {
        if !self.early.is_empty() {
            terminal.write(std::mem::take(&mut self.early));
        }
        self.terminal = Some(terminal);
        if self.is_asked_to_stop {
            self.stop();
        }
    }

    pub fn is_running(&self) -> bool {
        self.state == State::Running
    }

    pub fn stop(&mut self) {
        self.is_asked_to_stop = true;
        if let Some(terminal) = &self.terminal {
            terminal.stop();
        }
    }

    pub fn type_bytes(&mut self, bytes: impl FnOnce(bool, bool) -> Vec<u8>) {
        let Some(terminal) = &self.terminal else {
            return self.early.extend(bytes(false, false));
        };
        let (wants_application_keys, wants_marked_paste) = {
            let mut screen = terminal.look();
            screen.scroll(Scroll::Bottom);
            (screen.wants_application_keys(), screen.wants_marked_paste())
        };
        let bytes = bytes(wants_application_keys, wants_marked_paste);
        if !bytes.is_empty() {
            terminal.write(bytes);
        }
    }

    pub fn scroll(&mut self, scroll: Scroll) {
        self.found = None;
        if let Some(terminal) = &self.terminal {
            terminal.look().scroll(scroll);
        }
    }

    /// Goes to the next place in the code that the output names, or to the one before.
    pub fn find(&mut self, root: &Path, is_forward: bool) {
        let Some(terminal) = &self.terminal else {
            return;
        };
        let mut screen = terminal.look();
        let folders = [self.program.folder.as_path(), root];
        let places = find_places(&screen.history(), &folders);
        let at = |place: &Place| (place.row, place.letters.start);
        let shown = screen.first_row();
        let rows = usize::from(screen.size().rows);
        let found = match (&self.found, is_forward) {
            (Some(found), true) => places.iter().find(|place| at(place) > at(found)),
            (Some(found), false) => places.iter().rfind(|place| at(place) < at(found)),
            // Failures are read from the top, and the last one is what people want first.
            (None, true) => places.iter().find(|place| place.row >= shown),
            (None, false) => places.iter().rfind(|place| place.row < shown + rows),
        };
        let Some(found) = found.or(places.last().filter(|_| self.found.is_none())) else {
            return;
        };
        if found.row < shown {
            screen.scroll(Scroll::Up(shown - found.row + rows / 3));
        } else if found.row >= shown + rows {
            screen.scroll(Scroll::Down(found.row - shown - rows * 2 / 3));
        }
        self.found = Some(found.clone());
    }

    pub fn place(&self) -> Option<(PathBuf, u32, u32)> {
        let found = self.found.as_ref()?;
        Some((found.file.clone(), found.line, found.column))
    }

    pub fn mark(&self) -> Option<Mark> {
        self.found.as_ref().map(|found| Mark {
            row: found.row,
            letters: found.letters.clone(),
        })
    }

    /// New output can push old rows out, so the place may not be there any more.
    pub fn forget_place(&mut self) {
        self.found = None;
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use knockon_run::Size;

    use super::*;

    #[test]
    fn letters_typed_too_early_arrive_later() {
        let mut session = Session::new(1, Program::shell(Path::new("/")), 0);
        session.type_bytes(|_, _| b"ls".to_vec());
        session.type_bytes(|_, _| b"\r".to_vec());
        let size = Size {
            rows: 4,
            columns: 20,
        };
        let (terminal, typed) = Terminal::without_program(size);
        session.attach(terminal);
        assert_eq!(typed.try_iter().flatten().collect::<Vec<_>>(), b"ls\r");
    }
}
