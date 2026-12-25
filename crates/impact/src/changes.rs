use std::collections::{BTreeSet, HashMap};
use std::ops::Range;
use std::path::PathBuf;

use knockon_engine::{Declaration, Position, Role};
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
    pub holder: Option<Holder>,
    /// The same name before and now, when only its type can matter to others.
    pub types: Option<[Position; 2]>,
    /// Its lines in the new version.
    pub file: PathBuf,
    pub lines: Range<u32>,
    /// Names that are gone, and where they were. Code that still says them can break.
    pub gone: Vec<Position>,
    pub gone_names: Vec<String>,
}

#[derive(Debug)]
pub struct Holder {
    pub position: Position,
    /// Only the class itself makes such objects, so a new member can't be missing elsewhere.
    pub is_closed: bool,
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
                let before = old_keys.iter().position(|key| *key == new_keys[index]);
                if let Some(before) = before {
                    self.compare(&mut change, (old, before), (new, index));
                }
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
                    self.compare(&mut change, (old, index), (new, at));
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
        let holder = holder.and_then(|holder| {
            Some(Holder {
                position: disk.position(&keys[holder])?,
                is_closed: edit == EditKind::Added && new.has_private_members(holder),
            })
        });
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
            holder,
            types: None,
            file: self.path.clone(),
            lines: declaration.lines.clone(),
            gone: Vec::new(),
            gone_names: Vec::new(),
        }
    }

    fn removed(&self, old: &Source, index: usize, disk: &Disk<'_>, keys: &[String]) -> Change {
        let symbol = &old.declarations[index].symbol;
        let file = match (&self.new, &self.old_path) {
            (None, Some(old_path)) => old_path.clone(),
            _ => self.path.clone(),
        };
        let line = nearest(&self.unstaged, nearest(&self.replaced, symbol.line));
        let mut names = vec![symbol.name.clone()];
        names.retain(|name| name != "constructor" && is_name(name));
        let gone = names
            .iter()
            .map(|_| self.before(symbol.line, symbol.column));
        let gone = gone.collect();
        let holder = old.parent(index).and_then(|holder| {
            Some(Holder {
                position: disk.position(&keys[holder])?,
                is_closed: false,
            })
        });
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
            holder,
            types: None,
            file: self.path.clone(),
            lines: 0..0,
            gone,
            gone_names: names,
        }
    }

    fn before(&self, line: u32, column: u32) -> Position {
        Position {
            file: self.old_path.clone().unwrap_or_else(|| self.path.clone()),
            line,
            column,
        }
    }

    /// Finds out what is different about a symbol that exists in both versions.
    fn compare(&self, change: &mut Change, was: (&Source, usize), is: (&Source, usize)) {
        let ((old, before), (new, now)) = (was, is);
        let (before, now) = (&old.declarations[before], &new.declarations[now]);
        let is_value = !matches!(
            now.symbol.kind,
            SymbolKind::Class | SymbolKind::Interface | SymbolKind::Enum | SymbolKind::Type
        ) && now.symbol.name != "constructor";
        // `private` and `readonly` aren't part of a type, but others notice them.
        let modifiers = |source: &Source, declaration: &Declaration| {
            let line = source.line(declaration.symbol.line).trim_start();
            let end = line.find(&declaration.symbol.name).unwrap_or(line.len());
            line[..end].to_owned()
        };
        if is_value && modifiers(old, before) == modifiers(new, now) {
            let place = Position {
                file: self.path.clone(),
                line: now.symbol.line,
                column: now.symbol.column,
            };
            change.types = Some([self.before(before.symbol.line, before.symbol.column), place]);
        }
        self.find_gone_members(change, before, old, new);
    }

    // The members of a type or an object, and the parameters of a constructor, are only lines here.
    fn find_gone_members(
        &self,
        change: &mut Change,
        before: &Declaration,
        old: &Source,
        new: &Source,
    ) {
        let has_hidden_members = matches!(
            before.symbol.kind,
            SymbolKind::Type | SymbolKind::Property | SymbolKind::Variable
        ) || before.symbol.name == "constructor";
        if !has_hidden_members {
            return;
        }
        for replaced in &self.replaced {
            let kept: Vec<_> = replaced
                .new
                .clone()
                .map(|line| member(new.line(line)).1)
                .collect();
            let inside = replaced
                .old
                .clone()
                .filter(|line| before.lines.contains(line));
            for line in inside {
                let (column, name) = member(old.line(line));
                if !name.is_empty() && !kept.contains(&name) {
                    change.gone.push(self.before(line, column));
                    change.gone_names.push(name.to_owned());
                }
            }
        }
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

// `  readonly email?: string;` has `email` at column 12.
fn member(line: &str) -> (u32, &str) {
    let mut rest = line.trim_start();
    for modifier in ["public ", "protected ", "private ", "readonly "] {
        rest = rest.strip_prefix(modifier).unwrap_or(rest);
    }
    let start = line.len() - rest.len();
    let end = rest.find(|letter: char| !is_letter(letter));
    let (name, after) = rest.split_at(end.unwrap_or(rest.len()));
    let is_member = after.trim_start().starts_with([':', '?', '(', ',']);
    // Everything before the name is one byte wide.
    let column = u32::try_from(start + 1).unwrap_or(1);
    (column, if is_member { name } else { "" })
}

fn is_name(text: &str) -> bool {
    !text.is_empty() && text.chars().all(is_letter)
}

fn is_letter(letter: char) -> bool {
    letter.is_alphanumeric() || letter == '_' || letter == '$'
}
