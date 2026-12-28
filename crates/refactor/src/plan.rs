use std::path::{Path, PathBuf};

use knockon_engine::{ChangeKind, FileChange as Changed, Version};
use knockon_git::{Edit, Edits, Replaced};
use knockon_protocol::PlanNote;
use serde::{Deserialize, Serialize};

use crate::patch::{self, Lines};
use crate::project::is_code;

/// Everything that a refactoring would do. It can be shown, checked, written and turned around.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Plan {
    pub title: String,
    pub files: Vec<FileChange>,
    pub moved: Option<Move>,
    /// The old and the new name.
    pub renamed: Option<(String, String)>,
    #[serde(skip)]
    pub notes: Vec<PlanNote>,
    /// Other files that could break, by their place before the move.
    #[serde(skip)]
    pub reached: Vec<PathBuf>,
    /// This takes back the last refactoring.
    #[serde(skip)]
    pub is_undo: bool,
}

/// The new text of one file.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileChange {
    /// Where it is before the move.
    pub path: PathBuf,
    pub old: String,
    pub new: String,
    pub lines: Vec<Lines>,
}

/// A file or folder that gets another place.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Move {
    pub from: PathBuf,
    pub to: PathBuf,
    /// Every file that goes with it, by its old place.
    pub files: Vec<PathBuf>,
    /// Folders that were made for it, and go away again when they are empty.
    pub made: Vec<PathBuf>,
}

impl Move {
    /// Where a file is after the move.
    pub fn follow(&self, file: &Path) -> PathBuf {
        match file.strip_prefix(&self.from) {
            Ok(rest) if rest.as_os_str().is_empty() => self.to.clone(),
            Ok(rest) => self.to.join(rest),
            Err(_) => file.to_owned(),
        }
    }
}

impl Plan {
    pub fn new(title: String) -> Self {
        Self {
            title,
            files: Vec::new(),
            moved: None,
            renamed: None,
            notes: Vec::new(),
            reached: Vec::new(),
            is_undo: false,
        }
    }

    fn follow(&self, file: &Path) -> PathBuf {
        let moved = self.moved.as_ref();
        moved.map_or_else(|| file.to_owned(), |moved| moved.follow(file))
    }

    /// Files that only change their place.
    fn only_moved(&self) -> impl Iterator<Item = &PathBuf> {
        let moved = self.moved.iter().flat_map(|moved| &moved.files);
        moved.filter(|file| !self.files.iter().any(|change| change.path == **file))
    }

    pub fn file_count(&self) -> usize {
        self.files.len() + self.only_moved().count()
    }

    pub fn patch(&self, root: &Path) -> String {
        let short = |file: &Path| file.strip_prefix(root).unwrap_or(file).to_owned();
        let mut patch = String::new();
        for change in &self.files {
            let (from, to) = (short(&change.path), short(&self.follow(&change.path)));
            let texts = [change.old.as_str(), change.new.as_str()];
            patch::write(&mut patch, [&from, &to], texts, &change.lines);
        }
        for file in self.only_moved() {
            let (from, to) = (short(file), short(&self.follow(file)));
            patch::write(&mut patch, [&from, &to], ["", ""], &[]);
        }
        patch
    }

    /// The code as the plan would leave it.
    pub fn version(&self) -> Version {
        let mut version = Version::default();
        for change in &self.files {
            let path = self.follow(&change.path);
            version.texts.insert(path, change.new.clone());
        }
        for file in self.only_moved().filter(|file| is_code(file)) {
            let text = std::fs::read(file).unwrap_or_default();
            let text = String::from_utf8_lossy(&text).into_owned();
            version.texts.insert(self.follow(file), text);
        }
        if let Some(moved) = &self.moved {
            version.missing.clone_from(&moved.files);
        }
        version
    }

    pub fn edits(&self, root: &Path) -> Edits {
        let short = |file: &Path| file.strip_prefix(root).unwrap_or(file).to_owned();
        let edited = self.files.iter().map(|change| Edit {
            path: short(&self.follow(&change.path)),
            old_path: Some(short(&change.path)),
            old: Some(change.old.clone()),
            new: Some(change.new.clone()),
            replaced: change.lines.iter().map(replaced).collect(),
        });
        let moved = self.only_moved().filter(|file| is_code(file));
        let moved = moved.map(|file| {
            let text = std::fs::read(file).unwrap_or_default();
            let text = String::from_utf8_lossy(&text).into_owned();
            Edit {
                path: short(&self.follow(file)),
                old_path: Some(short(file)),
                old: Some(text.clone()),
                new: Some(text),
                replaced: Vec::new(),
            }
        });
        Edits {
            files: edited.chain(moved).collect(),
            ..Edits::default()
        }
    }

    /// The files to check for errors, by their new place. The edited ones come first.
    pub fn to_check(&self) -> Vec<PathBuf> {
        let edited = self.files.iter().map(|change| &change.path);
        let all = edited.chain(self.only_moved()).chain(&self.reached);
        let all = all.filter(|file| is_code(file));
        let mut files = Vec::new();
        crate::project::add_new(&mut files, all.map(|file| self.follow(file)));
        files
    }

    /// The same refactoring the other way around.
    pub fn reversed(&self) -> Self {
        let turn = |change: &FileChange| FileChange {
            path: self.follow(&change.path),
            old: change.new.clone(),
            new: change.old.clone(),
            lines: change.lines.iter().map(turned).collect(),
        };
        let moved = self.moved.as_ref().map(|moved| Move {
            from: moved.to.clone(),
            to: moved.from.clone(),
            files: moved.files.iter().map(|file| moved.follow(file)).collect(),
            made: moved.made.clone(),
        });
        let mut title = self.title.clone();
        if let Some(first) = title.get_mut(..1) {
            first.make_ascii_lowercase();
        }
        Self {
            title: format!("Undo {title}"),
            files: self.files.iter().map(turn).collect(),
            moved,
            renamed: self.renamed.clone().map(|(old, new)| (new, old)),
            notes: Vec::new(),
            reached: Vec::new(),
            is_undo: true,
        }
    }

    /// What the engine has to hear once the plan is written.
    pub fn changed_files(&self) -> Vec<Changed> {
        let mut changes = Vec::new();
        for change in &self.files {
            let to = self.follow(&change.path);
            if to == change.path {
                changes.push(changed(to, ChangeKind::Changed));
            }
        }
        for file in self.moved.iter().flat_map(|moved| &moved.files) {
            changes.push(changed(file.clone(), ChangeKind::Deleted));
            changes.push(changed(self.follow(file), ChangeKind::Created));
        }
        changes
    }
}

fn changed(file: PathBuf, kind: ChangeKind) -> Changed {
    Changed { file, kind }
}

fn replaced(lines: &Lines) -> Replaced {
    let Lines { old, new } = lines.clone();
    Replaced { old, new }
}

fn turned(lines: &Lines) -> Lines {
    Lines {
        old: lines.new.clone(),
        new: lines.old.clone(),
    }
}
