//! Asks for the new name of a symbol, or the new place of a file.

use std::path::{Path, PathBuf};

use knockon_protocol::{Location, Query};
use ratatui::crossterm::event::{KeyCode, KeyEvent};

use super::{Answer, Hints};
use crate::effect::Effect;
use crate::text::printable;
use crate::widgets::Input;

#[derive(Debug)]
pub struct RenameDialog {
    pub input: Input,
    old: String,
    place: Location,
}

impl RenameDialog {
    pub fn new(old: String, place: Location) -> Self {
        let input = Input::new(&old);
        Self { input, old, place }
    }

    pub fn title(&self) -> String {
        format!("Rename {}", printable(self.old.as_bytes()))
    }

    pub fn press(&mut self, key: &KeyEvent) -> Answer {
        if key.code != KeyCode::Enter {
            self.input.press(key);
            return Answer::Stay;
        }
        let name = self.input.text().trim().to_owned();
        if name.is_empty() || name == self.old {
            return Answer::Stay;
        }
        let title = format!("Rename {} to {name}", self.old);
        let Location { file, line, column } = self.place.clone();
        let query = Query::Rename {
            file,
            line,
            column,
            name,
        };
        Answer::Do(Effect::Preview(title, query))
    }
}

#[derive(Debug)]
pub struct MoveDialog {
    pub input: Input,
    root: PathBuf,
    /// Relative to the root, like everything that is typed.
    file: PathBuf,
    is_folder: bool,
}

impl MoveDialog {
    pub fn new(root: PathBuf, file: PathBuf) -> Self {
        let input = Input::new(&file.to_string_lossy());
        Self {
            input,
            root,
            file,
            is_folder: false,
        }
    }

    fn from(&self) -> &Path {
        match self.file.parent() {
            Some(folder) if self.is_folder => folder,
            _ => &self.file,
        }
    }

    fn has_folder(&self) -> bool {
        let folder = self.file.parent();
        folder.is_some_and(|folder| !folder.as_os_str().is_empty())
    }

    pub fn title(&self) -> String {
        let what = if self.is_folder { "the folder " } else { "" };
        let from = printable(self.from().as_os_str().as_encoded_bytes());
        format!("Move {what}{from}")
    }

    pub fn hints(&self) -> Hints {
        match (self.has_folder(), self.is_folder) {
            (false, _) => &[("enter", "preview"), ("esc", "cancel")],
            (_, false) => &[
                ("enter", "preview"),
                ("tab", "the whole folder"),
                ("esc", "cancel"),
            ],
            (_, true) => &[
                ("enter", "preview"),
                ("tab", "only the file"),
                ("esc", "cancel"),
            ],
        }
    }

    pub fn press(&mut self, key: &KeyEvent) -> Answer {
        match key.code {
            KeyCode::Tab if self.has_folder() => {
                self.is_folder = !self.is_folder;
                self.input = Input::new(&self.from().to_string_lossy());
            }
            KeyCode::Enter => {
                let to = self.input.text().trim().to_owned();
                let is_same = Path::new(&to) == self.from();
                if to.is_empty() || is_same {
                    return Answer::Stay;
                }
                let title = format!("Move {} to {to}", self.from().display());
                let query = Query::Move {
                    from: self.root.join(self.from()),
                    to: self.root.join(to),
                };
                return Answer::Do(Effect::Preview(title, query));
            }
            _ => self.input.press(key),
        }
        Answer::Stay
    }
}
