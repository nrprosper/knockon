use std::collections::{HashMap, HashSet, VecDeque};
use std::ops::Range;
use std::panic::resume_unwind;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::thread::{self, ScopedJoinHandle};

use knockon_engine::{Cancel, CodeEngine, EngineError, Position, Role};
use knockon_protocol::{AffectedTest, Location};

use crate::source::Source;

/// How many symbols are followed in one analysis. A change to a base class can reach thousands.
const LIMIT: u32 = 600;

/// How many symbols are asked about at the same time.
const TOGETHER: usize = 6;

/// Lines that depend on a change, and over how many steps.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Span {
    pub file: PathBuf,
    pub lines: Range<u32>,
    pub distance: u32,
}

/// What was found on the way from one change to everything that depends on it.
#[derive(Debug, Default)]
pub struct Walk {
    pub direct: Vec<Location>,
    pub spans: Vec<Span>,
    pub tests: Vec<AffectedTest>,
    /// Every symbol on the way, with the changed one.
    pub seen: HashSet<Location>,
    seen_tests: HashSet<(PathBuf, u32)>,
    waiting: VecDeque<(Location, u32)>,
}

impl Walk {
    pub fn join(&mut self, other: Self) {
        self.direct.extend(other.direct);
        self.spans.extend(other.spans);
        let tests = other.tests.into_iter();
        let new = tests.filter(|test| {
            let place = (test.location.file.clone(), test.location.line);
            self.seen_tests.insert(place)
        });
        self.tests.extend(new);
        self.seen.extend(other.seen);
        self.waiting.extend(other.waiting);
    }
}

/// Follows usages from symbol to symbol. It remembers what it asked, because changes overlap.
pub struct Explorer<'a> {
    engine: &'a dyn CodeEngine,
    cancel: &'a Cancel,
    sources: HashMap<PathBuf, Rc<Source>>,
    usages: HashMap<Location, Rc<Vec<Location>>>,
    /// Answers that came early. They count as asked when their turn comes.
    early: HashMap<Location, Vec<Location>>,
    left: u32,
}

impl<'a> Explorer<'a> {
    pub fn new(engine: &'a dyn CodeEngine, cancel: &'a Cancel) -> Self {
        Self {
            engine,
            cancel,
            sources: HashMap::new(),
            usages: HashMap::new(),
            early: HashMap::new(),
            left: LIMIT,
        }
    }

    /// Some code was reached but not followed.
    pub fn is_exhausted(&self) -> bool {
        self.left == 0
    }

    /// Finds what uses a symbol directly.
    pub fn start(&mut self, symbol: &Position) -> Result<Walk, EngineError> {
        let symbol = location(symbol);
        let mut walk = Walk::default();
        walk.seen.insert(symbol.clone());
        walk.waiting.push_back((symbol, 0));
        self.take_step(&mut walk)?;
        Ok(walk)
    }

    /// The same for something that no longer exists, but was used in these places.
    pub fn start_at(&mut self, places: &[Location]) -> Result<Walk, EngineError> {
        let mut walk = Walk::default();
        for place in places {
            self.visit(place, 0, &mut walk)?;
        }
        Ok(walk)
    }

    /// The lines of the symbol that is declared in a place.
    pub fn lines_of(&mut self, place: &Location) -> Result<Option<Range<u32>>, EngineError> {
        let source = self.source_of(&place.file)?;
        let mut declarations = source.declarations.iter();
        let found = declarations.find(|found| found.symbol.line == place.line);
        Ok(found.map(|found| found.lines.clone()))
    }

    /// The test that a line of code is in.
    pub fn test_at(&mut self, file: &Path, line: u32) -> Result<Option<AffectedTest>, EngineError> {
        let source = self.source_of(file)?;
        Ok(source.test_around(line).map(|(index, name)| AffectedTest {
            change: None,
            name,
            location: Location {
                file: file.to_owned(),
                line: source.declarations[index].symbol.line,
                column: 1,
            },
        }))
    }

    /// Follows a walk to its end, the closest symbols first.
    pub fn finish(&mut self, walk: &mut Walk) -> Result<(), EngineError> {
        while !walk.waiting.is_empty() && self.left > 0 {
            self.look_ahead(walk)?;
            self.take_step(walk)?;
        }
        Ok(())
    }

    /// Asks for the usages of the next few symbols at once, when the next one isn't known yet.
    fn look_ahead(&mut self, walk: &Walk) -> Result<(), EngineError> {
        let is_known =
            |symbol: &Location| self.usages.contains_key(symbol) || self.early.contains_key(symbol);
        let mut waiting = walk.waiting.iter().map(|(symbol, _)| symbol);
        if waiting.next().is_none_or(is_known) {
            return Ok(());
        }
        let next = walk.waiting.iter().map(|(symbol, _)| symbol);
        let next = next.filter(|symbol| !is_known(symbol));
        let next: Vec<_> = next.take(TOGETHER.min(self.left as usize)).collect();
        let (engine, cancel) = (self.engine, self.cancel);
        let found: Vec<_> = thread::scope(|scope| {
            let asked = next.iter().map(|symbol| {
                let position = position(symbol);
                scope.spawn(move || engine.usages(&position, cancel))
            });
            let asked: Vec<_> = asked.collect();
            asked.into_iter().map(ScopedJoinHandle::join).collect()
        });
        for (symbol, found) in next.into_iter().zip(found) {
            let found = found.unwrap_or_else(|panic| resume_unwind(panic))?;
            self.early.insert(symbol.clone(), found);
        }
        Ok(())
    }

    fn take_step(&mut self, walk: &mut Walk) -> Result<(), EngineError> {
        let Some((symbol, distance)) = walk.waiting.pop_front() else {
            return Ok(());
        };
        let usages = self.usages_of(&symbol)?;
        for usage in usages.iter().filter(|usage| **usage != symbol) {
            self.visit(usage, distance, walk)?;
        }
        Ok(())
    }

    fn visit(
        &mut self,
        usage: &Location,
        distance: u32,
        walk: &mut Walk,
    ) -> Result<(), EngineError> {
        let source = self.source_of(&usage.file)?;
        if source.is_import(usage.line) {
            return Ok(());
        }
        let around = source.innermost(usage.line);
        let declares = around.is_some_and(|index| {
            let symbol = &source.declarations[index].symbol;
            (symbol.line, symbol.column) == (usage.line, usage.column)
        });
        if distance == 0 && !declares {
            walk.direct.push(usage.clone());
        }
        let lines = around.map_or(usage.line..usage.line + 1, |index| {
            source.declarations[index].lines.clone()
        });
        walk.spans.push(Span {
            file: usage.file.clone(),
            lines,
            distance: distance + 1,
        });
        if let Some((index, name)) = source.test_around(usage.line) {
            let line = source.declarations[index].symbol.line;
            if walk.seen_tests.insert((usage.file.clone(), line)) {
                walk.tests.push(AffectedTest {
                    change: None,
                    name,
                    location: Location {
                        file: usage.file.clone(),
                        line,
                        column: 1,
                    },
                });
            }
        } else if let Some(next) = next_symbol(&source, around, &usage.file)
            && walk.seen.insert(next.clone())
        {
            walk.waiting.push_back((next, distance + 1));
        }
        Ok(())
    }

    fn usages_of(&mut self, symbol: &Location) -> Result<Rc<Vec<Location>>, EngineError> {
        if let Some(known) = self.usages.get(symbol) {
            return Ok(Rc::clone(known));
        }
        self.left = self.left.saturating_sub(1);
        let found = match self.early.remove(symbol) {
            Some(found) => found,
            None => self.engine.usages(&position(symbol), self.cancel)?,
        };
        let found = Rc::new(found);
        self.usages.insert(symbol.clone(), Rc::clone(&found));
        Ok(found)
    }

    fn source_of(&mut self, file: &Path) -> Result<Rc<Source>, EngineError> {
        if let Some(known) = self.sources.get(file) {
            return Ok(Rc::clone(known));
        }
        let text = std::fs::read(file).unwrap_or_default();
        let text = String::from_utf8_lossy(&text).into_owned();
        let declarations = self.engine.declarations(file, self.cancel)?;
        let source = Rc::new(Source::new(text, declarations));
        self.sources.insert(file.to_owned(), Rc::clone(&source));
        Ok(source)
    }
}

/// The symbol that passes a change on, when it is used around this place.
fn next_symbol(source: &Source, mut around: Option<usize>, file: &Path) -> Option<Location> {
    loop {
        let index = around?;
        let declaration = &source.declarations[index];
        let symbol = &declaration.symbol;
        // Whoever uses the class runs its constructor.
        if declaration.role == Role::Symbol && symbol.name != "constructor" {
            return Some(Location {
                file: file.to_owned(),
                line: symbol.line,
                column: symbol.column,
            });
        }
        around = source.parent(index);
    }
}

fn position(location: &Location) -> Position {
    Position {
        file: location.file.clone(),
        line: location.line,
        column: location.column,
    }
}

fn location(position: &Position) -> Location {
    Location {
        file: position.file.clone(),
        line: position.line,
        column: position.column,
    }
}
