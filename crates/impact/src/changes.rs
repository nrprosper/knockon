use std::collections::{BTreeSet, HashMap};
use std::ops::Range;
use std::path::PathBuf;

use knockon_engine::{Position, Role};
use knockon_git::Replaced;
use knockon_protocol::{AffectedTest, ChangedSymbol, EditKind, Location, SymbolKind};

use crate::lines::nearest;
use crate::source::{Source, is_code};

/// One edited file, in every version that matters.
#[derive(Debug, Default)]
pub struct EditedFile {
    pub path: PathBuf,
    pub old_path: Option<PathBuf>,
    pub replaced: Vec<Replaced>,
    pub old: Option<Source>,
    pub new: Option<Source>,
    /// The file on disk, when it has edits that aren't looked at.
    pub disk: Option<Source>,
    /// How the lines on disk differ from the new version.
    pub unstaged: Vec<Replaced>,
}

#[derive(Debug)]
pub struct Change {
    pub symbol: ChangedSymbol,
    /// Where to ask for usages. A removed symbol has no such place.
    pub position: Option<Position>,
    /// The type it belongs to, when the shape of that type changed.
    pub holder: Option<Position>,
    /// Its lines in the new version.
    pub file: PathBuf,
    pub lines: Range<u32>,
    /// Names that are gone. Code that still says them can break.
    pub gone: Vec<String>,
}

#[derive(Debug, Default)]
pub struct Changes {
    pub symbols: Vec<Change>,
    pub tests: Vec<AffectedTest>,
}

impl EditedFile {
    /// Works out which symbols the edited lines belong to.
    pub fn changes(&self) -> Changes {
        let nothing = Source::default();
        let old = self.old.as_ref().unwrap_or(&nothing);
        let new = self.new.as_ref().unwrap_or(&nothing);
        let (old_keys, new_keys) = (old.keys(), new.keys());
        let mut found = Changes::default();
        let (mut in_old, mut in_new) = (BTreeSet::new(), BTreeSet::new());
        for Replaced { old: was, new: is } in &self.replaced {
            if code(old, was) == code(new, is) {
                continue;
            }
            in_old.extend(touched(old, was));
            in_new.extend(touched(new, is));
        }

        let disk = Disk::new(self, new);
        for index in in_new {
            if new.declarations[index].role == Role::Test {
                found.tests.extend(self.test(new, index));
                continue;
            }
            let edit = match old_keys.contains(&new_keys[index]) {
                true => EditKind::Changed,
                false => EditKind::Added,
            };
            let is_part = std::iter::successors(new.parent(index), |index| new.parent(*index))
                .any(|above| !old_keys.contains(&new_keys[above]));
            if !is_part {
                let mut change = self.change(new, index, edit, &disk, &new_keys);
                change.gone = self.old_names(old, new, &new_keys[index], &old_keys);
                found.symbols.push(change);
            }
        }
        for index in in_old {
            let key = &old_keys[index];
            let is_part = std::iter::successors(old.parent(index), |index| old.parent(*index))
                .any(|above| !new_keys.contains(&old_keys[above]));
            if is_part || old.declarations[index].role != Role::Symbol {
                continue;
            }
            match new_keys.iter().position(|found| found == key) {
                None => found
                    .symbols
                    .push(self.removed(old, index, &disk, &old_keys)),
                // Only lines were taken out of it, so nothing new points to it.
                Some(at) if !found.symbols.iter().any(|known| known.is(new, at)) => {
                    let mut change = self.change(new, at, EditKind::Changed, &disk, &new_keys);
                    change.gone = self.old_names(old, new, key, &old_keys);
                    found.symbols.push(change);
                }
                Some(_) => {}
            }
        }
        found
    }

    fn change(
        &self,
        new: &Source,
        index: usize,
        edit: EditKind,
        disk: &Disk<'_>,
        keys: &[String],
    ) -> Change {
        let declaration = &new.declarations[index];
        let symbol = &declaration.symbol;
        let position = disk.position(&keys[index]);
        let changes_shape = edit != EditKind::Changed || symbol.kind == SymbolKind::Property;
        let holder = new.parent(index).filter(|_| changes_shape);
        let location = position.as_ref().map_or_else(
            || Location {
                file: self.path.clone(),
                line: nearest(&self.unstaged, symbol.line),
                column: 1,
            },
            |position| Location {
                file: position.file.clone(),
                line: position.line,
                column: position.column,
            },
        );
        Change {
            symbol: ChangedSymbol {
                id: 0,
                name: symbol.name.clone(),
                container: container(new, index),
                kind: symbol.kind,
                edit,
                location,
            },
            position,
            holder: holder.and_then(|holder| disk.position(&keys[holder])),
            file: self.path.clone(),
            lines: declaration.lines.clone(),
            gone: Vec::new(),
        }
    }

    fn removed(&self, old: &Source, index: usize, disk: &Disk<'_>, keys: &[String]) -> Change {
        let symbol = &old.declarations[index].symbol;
        let file = match (&self.new, &self.old_path) {
            (None, Some(old_path)) => old_path.clone(),
            _ => self.path.clone(),
        };
        let line = nearest(&self.unstaged, nearest(&self.replaced, symbol.line));
        let mut gone = vec![symbol.name.clone()];
        gone.retain(|name| name != "constructor" && is_name(name));
        Change {
            symbol: ChangedSymbol {
                id: 0,
                name: symbol.name.clone(),
                container: container(old, index),
                kind: symbol.kind,
                edit: EditKind::Removed,
                location: Location {
                    file,
                    line,
                    column: 1,
                },
            },
            position: None,
            holder: old
                .parent(index)
                .and_then(|holder| disk.position(&keys[holder])),
            file: self.path.clone(),
            lines: 0..0,
            gone,
        }
    }

    // The members of a type or an object, and the parameters of a constructor, are only lines here.
    fn old_names(&self, old: &Source, new: &Source, key: &str, old_keys: &[String]) -> Vec<String> {
        let Some(index) = old_keys.iter().position(|found| found == key) else {
            return Vec::new();
        };
        let declaration = &old.declarations[index];
        let has_hidden_members = matches!(
            declaration.symbol.kind,
            SymbolKind::Type | SymbolKind::Property | SymbolKind::Variable
        ) || declaration.symbol.name == "constructor";
        if !has_hidden_members {
            return Vec::new();
        }
        let inside = |replaced: &&Replaced| {
            replaced.old.start < declaration.lines.end && declaration.lines.start < replaced.old.end
        };
        let mut gone = Vec::new();
        for replaced in self.replaced.iter().filter(inside) {
            let kept: Vec<_> = replaced
                .new
                .clone()
                .map(|line| member(new.line(line)))
                .collect();
            for line in replaced.old.clone() {
                let name = member(old.line(line));
                if !name.is_empty() && !kept.contains(&name) {
                    gone.push(name.to_owned());
                }
            }
        }
        gone
    }

    fn test(&self, new: &Source, index: usize) -> Option<AffectedTest> {
        let line = new.declarations[index].symbol.line;
        let (_, name) = new.test_around(line)?;
        Some(AffectedTest {
            change: None,
            name,
            location: Location {
                file: self.path.clone(),
                line: nearest(&self.unstaged, line),
                column: 1,
            },
        })
    }
}

impl Change {
    fn is(&self, new: &Source, index: usize) -> bool {
        self.symbol.edit != EditKind::Removed
            && self.lines == new.declarations[index].lines
            && self.symbol.name == new.declarations[index].symbol.name
    }
}

/// Finds the place of a symbol on disk, where the engine looks.
struct Disk<'a> {
    file: &'a EditedFile,
    source: &'a Source,
    keys: HashMap<String, usize>,
}

impl<'a> Disk<'a> {
    fn new(file: &'a EditedFile, new: &'a Source) -> Self {
        let source = file.disk.as_ref().unwrap_or(new);
        let keys = source.keys().into_iter().enumerate();
        Self {
            file,
            source,
            keys: keys.map(|(index, key)| (key, index)).collect(),
        }
    }

    fn position(&self, key: &str) -> Option<Position> {
        let symbol = &self.source.declarations[*self.keys.get(key)?].symbol;
        Some(Position {
            file: self.file.path.clone(),
            line: symbol.line,
            column: symbol.column,
        })
    }
}

fn container(source: &Source, index: usize) -> Option<String> {
    let above = source.parent(index)?;
    Some(source.declarations[above].symbol.name.clone())
}

// Without blanks and comments, so formatting alone is no change.
fn code(source: &Source, lines: &Range<u32>) -> String {
    let lines = lines.clone().map(|line| source.line(line));
    let lines = lines.filter(|line| {
        let line = line.trim_start();
        !["//", "/*", "*"].iter().any(|mark| line.starts_with(mark))
    });
    lines
        .flat_map(|line| line.chars().filter(|letter| !letter.is_whitespace()))
        .collect()
}

fn touched(source: &Source, lines: &Range<u32>) -> BTreeSet<usize> {
    let lines = lines
        .clone()
        .filter(|line| is_code(source.line(*line)) && !source.is_import(*line));
    lines
        .filter_map(|line| {
            let constructor = source.constructor_around(line);
            let mut index = constructor.or_else(|| source.innermost(line))?;
            while source.declarations[index].role == Role::Callback {
                index = source.parent(index)?;
            }
            Some(index)
        })
        .collect()
}

// `  readonly email?: string;` starts with `email`.
fn member(line: &str) -> &str {
    let mut line = line.trim_start();
    for modifier in ["public ", "protected ", "private ", "readonly "] {
        line = line.strip_prefix(modifier).unwrap_or(line);
    }
    let end = line.find(|letter: char| !is_letter(letter));
    let (name, rest) = line.split_at(end.unwrap_or(line.len()));
    let is_member = rest.trim_start().starts_with([':', '?', '(', ',']);
    if is_member { name } else { "" }
}

fn is_name(text: &str) -> bool {
    !text.is_empty() && text.chars().all(is_letter)
}

fn is_letter(letter: char) -> bool {
    letter.is_alphanumeric() || letter == '_' || letter == '$'
}
