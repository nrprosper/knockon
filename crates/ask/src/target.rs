use std::fs;
use std::path::{Path, PathBuf};

use knockon_protocol::{Location, OutlineSymbol, Query, Response, Symbol};
use serde::Serialize;

use crate::text::{count, kind};
use crate::{AskError, Connection, Project};

const CODE: [&str; 8] = [".ts", ".tsx", ".mts", ".cts", ".js", ".jsx", ".mjs", ".cjs"];
/// How many choices are listed when a name isn't clear.
const CHOICES: usize = 12;

/// A symbol in the words of whoever asks: a name, a place, or both.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Target {
    /// Such as `findOne` or `UsersService.findOne`.
    pub name: Option<String>,
    pub file: Option<PathBuf>,
    pub line: Option<u32>,
    pub column: Option<u32>,
}

/// The one symbol that was meant.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Found {
    pub name: String,
    pub location: Location,
}

impl Target {
    /// Reads `UsersService.findOne`, `src/users.ts:findOne`, `src/users.ts:15:findOne` and
    /// `src/users.ts:15:3`.
    pub fn parse(text: &str) -> Self {
        let mut parts = text.split(':');
        let first = parts.next().unwrap_or_default();
        let is_file = first.contains('/') || CODE.iter().any(|ending| first.ends_with(ending));
        if !is_file {
            let name = Some(text.to_owned());
            return Self {
                name,
                ..Self::default()
            };
        }
        let mut target = Self {
            file: Some(first.into()),
            ..Self::default()
        };
        for part in parts {
            match part.parse() {
                Ok(number) if target.line.is_none() => target.line = Some(number),
                Ok(number) => target.column = Some(number),
                Err(_) => target.name = Some(part.to_owned()),
            }
        }
        target
    }

    pub(crate) fn find(
        &self,
        project: &Project,
        connection: &mut Connection,
    ) -> Result<Found, AskError> {
        let name = self
            .name
            .as_deref()
            .map(str::trim)
            .filter(|name| !name.is_empty());
        let Some(file) = &self.file else {
            let name = name.ok_or_else(|| AskError::new("say the name of a symbol, or a place"))?;
            return find_by_name(name, project, connection);
        };
        let file = project.find(file)?;
        let text = fs::read_to_string(&file)
            .map_err(|error| AskError::Failed(format!("can't read {}: {error}", file.display())))?;
        let source = Source {
            shown: project.shorten(&file).display().to_string(),
            file,
            text,
        };
        match (self.line, self.column, name) {
            (Some(line), Some(column), _) => source.at(line, column),
            (Some(line), None, Some(name)) => source.name_in_line(line, name),
            (Some(line), None, None) => source.declared_in_line(line, connection),
            (None, _, Some(name)) => source.name(name, connection),
            (None, _, None) => {
                let reason = format!("say which symbol of {} you mean", source.shown);
                Err(AskError::Failed(reason))
            }
        }
    }
}

struct Source {
    file: PathBuf,
    shown: String,
    text: String,
}

impl Source {
    fn at(&self, line: u32, column: u32) -> Result<Found, AskError> {
        let text = self.line(line)?;
        let start =
            words(text).rfind(|(start, word)| *start <= column && column <= start + units(word));
        let Some((_, name)) = start else {
            let reason = format!("there is no name at {}:{line}:{column}", self.shown);
            return Err(AskError::Failed(reason));
        };
        Ok(self.found(name, line, column))
    }

    fn name_in_line(&self, line: u32, name: &str) -> Result<Found, AskError> {
        let last = last_part(name);
        if let Some(column) = column_of(self.line(line)?, last) {
            return Ok(self.found(name, line, column));
        }
        let lines = (1..).zip(self.text.lines());
        let others: Vec<_> = lines
            .filter(|(_, text)| column_of(text, last).is_some())
            .map(|(line, _)| line.to_string())
            .take(CHOICES)
            .collect();
        let hint = match others.as_slice() {
            [] => "and it isn't in that file".to_owned(),
            lines => format!("but in line {}", lines.join(", ")),
        };
        let reason = format!("{last} isn't in line {line} of {}, {hint}", self.shown);
        Err(AskError::Failed(reason))
    }

    fn declared_in_line(&self, line: u32, connection: &mut Connection) -> Result<Found, AskError> {
        self.line(line)?;
        let outline = outline(&self.file, connection)?;
        if let Some(symbol) = outline.iter().find(|symbol| symbol.line == line) {
            return Ok(self.found(&symbol.name, line, symbol.column));
        }
        let reason = format!(
            "nothing is declared in line {line} of {}, so say which name you mean",
            self.shown
        );
        Err(AskError::Failed(reason))
    }

    /// What the file declares comes first, then the first place that mentions it.
    fn name(&self, name: &str, connection: &mut Connection) -> Result<Found, AskError> {
        let (container, last) = split(name);
        let outline = outline(&self.file, connection)?;
        let declared: Vec<_> = (0..outline.len())
            .filter(|index| outline[*index].name == last)
            .filter(|index| {
                container.is_none_or(|container| owner(&outline, *index) == Some(container))
            })
            .collect();
        let choices: Vec<_> = declared
            .iter()
            .map(|index| {
                let symbol = &outline[*index];
                let owner = owner(&outline, *index);
                let name = join(owner, &symbol.name);
                let shown = format!(
                    "{} {name} at {}:{}",
                    kind(symbol.kind),
                    self.shown,
                    symbol.line
                );
                (self.found(&name, symbol.line, symbol.column), shown)
            })
            .collect();
        if !choices.is_empty() {
            return only(name, choices);
        }
        let mentioned = (1..)
            .zip(self.text.lines())
            .find_map(|(line, text)| Some((line, column_of(text, last)?)));
        let (line, column) =
            mentioned.ok_or_else(|| AskError::Failed(format!("{} has no {name}", self.shown)))?;
        Ok(self.found(name, line, column))
    }

    fn line(&self, line: u32) -> Result<&str, AskError> {
        let index = (line as usize).checked_sub(1);
        let found = index.and_then(|index| self.text.lines().nth(index));
        found.ok_or_else(|| AskError::Failed(format!("{} has no line {line}", self.shown)))
    }

    fn found(&self, name: &str, line: u32, column: u32) -> Found {
        Found {
            name: name.to_owned(),
            location: Location {
                file: self.file.clone(),
                line,
                column,
            },
        }
    }
}

fn find_by_name(
    name: &str,
    project: &Project,
    connection: &mut Connection,
) -> Result<Found, AskError> {
    let (container, last) = split(name);
    let (symbols, _) = symbols(last, connection)?;
    let is_meant = |symbol: &&Symbol| {
        symbol.name == last && container.is_none_or(|wanted| is_owner(symbol, wanted))
    };
    let shown = |symbol: &Symbol| {
        let at = &symbol.location;
        let name = join(symbol.container.as_deref(), &symbol.name);
        let file = project.shorten(&at.file).display();
        format!("{} {name} at {file}:{}", kind(symbol.kind), at.line)
    };
    let choices: Vec<_> = symbols
        .iter()
        .filter(is_meant)
        .map(|symbol| {
            let found = Found {
                name: join(symbol.container.as_deref(), &symbol.name),
                location: symbol.location.clone(),
            };
            (found, shown(symbol))
        })
        .collect();
    if choices.is_empty() {
        let close: Vec<_> = symbols.iter().take(CHOICES).map(shown).collect();
        let hint = match close.as_slice() {
            [] => String::new(),
            close => format!(". Close to it:\n  {}", close.join("\n  ")),
        };
        return Err(AskError::Failed(format!("nothing is called {name}{hint}")));
    }
    only(name, choices)
}

fn only(name: &str, mut choices: Vec<(Found, String)>) -> Result<Found, AskError> {
    // Overloads and merged declarations are one symbol in several places.
    let first = &choices[0].0;
    let is_same =
        |found: &Found| found.name == first.name && found.location.file == first.location.file;
    if choices.iter().all(|(found, _)| is_same(found)) {
        return Ok(choices.swap_remove(0).0);
    }
    let shown: Vec<_> = choices
        .iter()
        .take(CHOICES)
        .map(|(_, shown)| &**shown)
        .collect();
    let more = match choices.len().checked_sub(CHOICES) {
        Some(more @ 1..) => format!("\n  … and {more} more"),
        _ => String::new(),
    };
    Err(AskError::Failed(format!(
        "{name} can mean {}. Add its class or its file:\n  {}{more}",
        count(choices.len(), "symbol"),
        shown.join("\n  ")
    )))
}

pub fn symbols(text: &str, connection: &mut Connection) -> Result<(Vec<Symbol>, bool), AskError> {
    let text = text.to_owned();
    connection.ask_once(Query::Symbols { text }, |response| match response {
        Response::Symbols {
            symbols,
            is_partial,
        } => Some((symbols, is_partial)),
        _ => None,
    })
}

pub fn outline(file: &Path, connection: &mut Connection) -> Result<Vec<OutlineSymbol>, AskError> {
    let file = file.to_owned();
    connection.ask_once(Query::Outline { file }, |response| match response {
        Response::Outline { symbols } => Some(symbols),
        _ => None,
    })
}

/// The symbol that holds another one.
fn owner(outline: &[OutlineSymbol], index: usize) -> Option<&str> {
    let depth = outline[index].depth;
    let before = outline[..index].iter().rev();
    let owner = before
        .take_while(|_| depth > 0)
        .find(|symbol| symbol.depth < depth);
    owner.map(|symbol| symbol.name.as_str())
}

fn is_owner(symbol: &Symbol, wanted: &str) -> bool {
    let container = symbol.container.as_deref().unwrap_or_default();
    container == wanted || last_part(container) == wanted
}

fn split(name: &str) -> (Option<&str>, &str) {
    match name.rsplit_once('.') {
        Some((container, last)) => (Some(last_part(container)), last),
        None => (None, name),
    }
}

fn last_part(name: &str) -> &str {
    name.rsplit('.').next().unwrap_or(name)
}

fn join(container: Option<&str>, name: &str) -> String {
    match container {
        Some(container) if !container.is_empty() => format!("{container}.{name}"),
        _ => name.to_owned(),
    }
}

fn column_of(line: &str, name: &str) -> Option<u32> {
    words(line)
        .find(|(_, word)| *word == name)
        .map(|(start, _)| start)
}

/// Every name of a line with its column, which counts UTF-16 units from 1.
fn words(line: &str) -> impl DoubleEndedIterator<Item = (u32, &str)> {
    let is_part = |letter: char| letter.is_alphanumeric() || letter == '_' || letter == '$';
    let mut found = Vec::new();
    let mut column = 1;
    for piece in line.split_inclusive(|letter| !is_part(letter)) {
        let word = piece.trim_end_matches(|letter| !is_part(letter));
        if !word.is_empty() {
            found.push((column, word));
        }
        column += units(piece);
    }
    found.into_iter()
}

fn units(text: &str) -> u32 {
    u32::try_from(text.encode_utf16().count()).unwrap_or(u32::MAX)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_names_and_places() {
        let target = |name: Option<&str>, file: Option<&str>, line, column| Target {
            name: name.map(Into::into),
            file: file.map(Into::into),
            line,
            column,
        };
        for (text, expected) in [
            ("A.run", target(Some("A.run"), None, None, None)),
            (
                "src/a.ts:run",
                target(Some("run"), Some("src/a.ts"), None, None),
            ),
            ("a.ts:4", target(None, Some("a.ts"), Some(4), None)),
            ("a.ts:4:7", target(None, Some("a.ts"), Some(4), Some(7))),
            (
                "a.ts:4:A.run",
                target(Some("A.run"), Some("a.ts"), Some(4), None),
            ),
        ] {
            assert_eq!(Target::parse(text), expected, "{text}");
        }
    }

    #[test]
    fn columns_count_like_typescript_does() {
        assert_eq!(column_of("  a.run(🚀, runner, run2)", "run"), Some(5));
        assert_eq!(column_of("'🚀' + run", "run"), Some(8));
        assert_eq!(column_of("runner", "run"), None);
        assert_eq!(column_of("$id + id", "id"), Some(7));
    }
}
