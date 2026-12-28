use std::collections::BTreeMap;
use std::collections::btree_map::Entry;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use knockon_protocol::{Location, PlanNote};

use crate::error::{Result, refuse};
use crate::patch::{changed_lines, edited};
use crate::plan::FileChange;
use crate::project::Project;
use crate::text::Text;

/// Edits that are still being collected.
pub struct Draft<'a> {
    project: Project<'a>,
    files: BTreeMap<PathBuf, FileDraft>,
    pub notes: Vec<PlanNote>,
}

struct FileDraft {
    text: Rc<Text>,
    edits: Edits,
}

/// The new text for each range, which never overlap.
pub type Edits = BTreeMap<(usize, usize), String>;

impl<'a> Draft<'a> {
    pub fn new(project: Project<'a>) -> Self {
        Self {
            project,
            files: BTreeMap::new(),
            notes: Vec::new(),
        }
    }

    pub fn text(&mut self, file: &Path) -> Result<Rc<Text>> {
        Ok(Rc::clone(&self.file(file)?.text))
    }

    fn file(&mut self, file: &Path) -> Result<&mut FileDraft> {
        let short = self.project.short(file);
        match self.files.entry(file.to_owned()) {
            Entry::Occupied(known) => Ok(known.into_mut()),
            Entry::Vacant(new) => {
                if std::fs::symlink_metadata(file)?.is_symlink() {
                    return refuse(format!("{short} is a link to another file"));
                }
                let Ok(content) = String::from_utf8(std::fs::read(file)?) else {
                    return refuse(format!("{short} isn't UTF-8 text"));
                };
                Ok(new.insert(FileDraft {
                    text: Rc::new(Text::new(content)),
                    edits: Edits::new(),
                }))
            }
        }
    }

    /// Edits inside the range are given up, so the new text has to contain them.
    pub fn replace(&mut self, file: &Path, range: Range<usize>, new: String) -> Result<()> {
        if !self.project.owns(file) {
            let short = self.project.short(file);
            return refuse(format!("{short} isn't part of the project's own code"));
        }
        let edits = &mut self.file(file)?.edits;
        edits.retain(|(start, end), _| !(range.start <= *start && *end <= range.end));
        let mut ranges = edits.keys();
        if ranges.any(|(start, end)| *start < range.end && range.start < *end) {
            let short = self.project.short(file);
            return refuse(format!("Two edits of {short} contradict each other"));
        }
        edits.insert((range.start, range.end), new);
        Ok(())
    }

    pub fn has_edit(&self, file: &Path, range: &Range<usize>) -> bool {
        let file = self.files.get(file);
        file.is_some_and(|file| file.edits.contains_key(&(range.start, range.end)))
    }

    /// The text of a range with the edits so far.
    pub fn rendered(&mut self, file: &Path, range: Range<usize>) -> Result<String> {
        let file = self.file(file)?;
        Ok(edited(file.text.content(), range, &file.edits))
    }

    /// The new text that starts at a byte of the old one.
    pub fn edit_at(&self, file: &Path, byte: usize) -> Option<&str> {
        let mut edits = self.files.get(file)?.edits.range((byte, 0)..);
        let ((start, _), new) = edits.next()?;
        (*start == byte).then_some(new)
    }

    /// Where a byte of the old text would be.
    pub fn moved(&self, file: &Path, byte: usize) -> usize {
        let edits = self.files.get(file).map(|file| &file.edits);
        let before = edits.into_iter().flatten();
        let before = before.take_while(|((_, end), _)| *end <= byte);
        let shift = |at: usize, ((start, end), new): (&(usize, usize), &String)| {
            at + new.len() - (end - start)
        };
        before.fold(byte, shift)
    }

    pub fn note(&mut self, text: impl Into<String>, location: Location) {
        let text = text.into();
        self.notes.push(PlanNote { text, location });
    }

    pub fn is_empty(&self) -> bool {
        self.files.values().all(|file| file.edits.is_empty())
    }

    pub fn edited_files(&self) -> Vec<PathBuf> {
        let edited = self.files.iter().filter(|(_, file)| !file.edits.is_empty());
        edited.map(|(path, _)| path.clone()).collect()
    }

    pub fn finish(self) -> (Vec<FileChange>, Vec<PlanNote>) {
        let edited_files = self.files.into_iter();
        let changes = edited_files.filter_map(|(path, file)| {
            let old = file.text.content().to_owned();
            let new = edited(&old, 0..old.len(), &file.edits);
            let lines = changed_lines(&file.text, &file.edits);
            (new != old).then_some(FileChange {
                path,
                old,
                new,
                lines,
            })
        });
        let mut notes = self.notes;
        notes.sort_unstable();
        notes.dedup();
        (changes.collect(), notes)
    }
}
