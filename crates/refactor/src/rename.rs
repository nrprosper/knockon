use std::collections::{BTreeMap, HashSet};
use std::ops::Range;
use std::path::PathBuf;

use knockon_engine::{Kind, Position};
use knockon_protocol::{Location, SymbolKind};

use crate::draft::Draft;
use crate::error::{Result, refuse};
use crate::meaning;
use crate::names::{check, is_reserved, name_at};
use crate::plan::Plan;
use crate::project::{Project, add_new, position};

/// How many files of a type's users are checked for errors.
const MAX_REACHED: usize = 300;

/// Plans another name for the symbol at a position, everywhere it is used.
pub fn rename(project: Project<'_>, at: &Position, new: &str) -> Result<Plan> {
    let mut draft = Draft::new(project);
    let old = name_of(&mut draft, at)?;
    check(&old, new)?;
    let start = declaration(project, &mut draft, at, &old)?;
    if is_reserved(new) && !is_member(project, &start)? {
        return refuse(format!("“{new}” is a word of the language"));
    }
    let mut edits = collect(project, &mut draft, &start, &old, new)?;
    // The name here can stand for something else than its origin, such as a default import.
    if start != *at && !holds(&mut draft, &edits, at)? {
        edits = collect(project, &mut draft, at, &old, new)?;
    }
    if edits.is_empty() {
        return refuse(format!("{old} can't get another name"));
    }
    let mut left_out = HashSet::new();
    for ((file, start, end), text) in edits {
        if project.owns(&file) {
            draft.replace(&file, start..end, text)?;
        } else if left_out.insert(file.clone()) {
            let text = format!("still says {old}, because knockon doesn't change it");
            draft.note(text, first_line(file));
        }
    }
    let mut plan = Plan::new(format!("Rename {old} to {new}"));
    let edited = draft.edited_files();
    let mut reached = users_of_type(project, &start)?;
    if reached.len() > MAX_REACHED {
        let all = reached.len();
        let text = format!("only {MAX_REACHED} of the {all} files that use this type are checked");
        draft.note(
            text,
            Location {
                file: start.file.clone(),
                line: start.line,
                column: start.column,
            },
        );
        reached.truncate(MAX_REACHED);
    }
    let version = meaning::version(&mut draft)?;
    meaning::compare(project, &mut draft, &start, &edited, &version, (&old, new))?;
    (plan.files, plan.notes) = draft.finish();
    plan.reached = reached;
    plan.renamed = Some((old, new.to_owned()));
    Ok(plan)
}

type Collected = BTreeMap<(PathBuf, usize, usize), String>;

/// Asks for the edits, and goes on where the engine would keep the old name with an alias.
pub fn collect(
    project: Project<'_>,
    draft: &mut Draft<'_>,
    start: &Position,
    old: &str,
    new: &str,
) -> Result<Collected> {
    let alias = format!("{new} as {old}");
    let mut found = Collected::new();
    let mut waiting = vec![start.clone()];
    let mut asked = HashSet::new();
    while let Some(position) = waiting.pop() {
        for edit in project.engine.rename(&position, new, project.cancel)? {
            let file = &edit.start.file;
            let text = draft.text(file)?;
            let from = text.at(edit.start.line, edit.start.column);
            let to = text.at(edit.end_line, edit.end_column);
            let range = from.zip(to).filter(|(from, to)| from <= to);
            let was = range.map(|(from, to)| text.slice(from..to));
            let (Some((from, to)), Some(was)) = (range, was) else {
                return outdated(project, file);
            };
            if was.trim_matches(['\'', '"', '`']) != old {
                return outdated(project, file);
            }
            let key = (file.clone(), from, to);
            if edit.text == alias {
                if asked.insert(key.clone()) {
                    waiting.push(self::position(&edit.start));
                }
                found.insert(key, new.to_owned());
            } else if !asked.contains(&key) {
                found.insert(key, edit.text);
            }
        }
    }
    Ok(found)
}

fn outdated<T>(project: Project<'_>, file: &std::path::Path) -> Result<T> {
    let short = project.short(file);
    refuse(format!("{short} is being read again. Try once more"))
}

fn holds(draft: &mut Draft<'_>, edits: &Collected, at: &Position) -> Result<bool> {
    let range = name_range(draft, at)?;
    let mut places = edits.keys();
    Ok(places
        .any(|(file, start, end)| *file == at.file && *start <= range.start && range.end <= *end))
}

pub fn name_range(draft: &mut Draft<'_>, at: &Position) -> Result<Range<usize>> {
    let text = draft.text(&at.file)?;
    let byte = text.at(at.line, at.column);
    match byte.and_then(|byte| name_at(text.content(), byte)) {
        Some(range) => Ok(range),
        None => refuse("There is no name here"),
    }
}

pub fn name_of(draft: &mut Draft<'_>, at: &Position) -> Result<String> {
    let range = name_range(draft, at)?;
    Ok(draft.text(&at.file)?.slice(range).to_owned())
}

/// Whether a name always has something in front of it, such as `users.`.
fn is_member(project: Project<'_>, at: &Position) -> Result<bool> {
    let kinds = [
        Kind::Method,
        Kind::MethodSignature,
        Kind::Property,
        Kind::PropertySignature,
        Kind::Getter,
        Kind::Assignment,
        Kind::EnumMember,
    ];
    let syntax = project.syntax(&at.file)?;
    let holder = syntax.at(at.line, at.column).and_then(|node| node.parent());
    Ok(holder.is_some_and(|holder| kinds.contains(&holder.kind())))
}

/// Goes from a use of a name to where it comes from, as long as the name stays the same.
fn declaration(
    project: Project<'_>,
    draft: &mut Draft<'_>,
    at: &Position,
    old: &str,
) -> Result<Position> {
    let found = project.engine.definition(at, project.cancel)?;
    for place in &found {
        if !project.owns(&place.file) {
            let short = project.short(&place.file);
            return refuse(format!(
                "{old} is declared in {short}, which isn't part of the project's own code"
            ));
        }
    }
    for place in found.iter().map(position) {
        if name_of(draft, &place).is_ok_and(|name| name == old) {
            return Ok(place);
        }
    }
    Ok(at.clone())
}

/// Files that use the type which a member belongs to. Two types can fit without naming each
/// other's members, so these can break where the name itself isn't used.
fn users_of_type(project: Project<'_>, member: &Position) -> Result<Vec<PathBuf>> {
    let declarations = project.engine.declarations(&member.file, project.cancel)?;
    let is_type = |kind| {
        matches!(
            kind,
            SymbolKind::Class | SymbolKind::Interface | SymbolKind::Type
        )
    };
    let mut holders = declarations.iter().filter(|declaration| {
        let symbol = &declaration.symbol;
        let is_itself = (symbol.line, symbol.column) == (member.line, member.column);
        is_type(symbol.kind) && declaration.lines.contains(&member.line) && !is_itself
    });
    let Some(holder) = holders.next_back() else {
        return Ok(Vec::new());
    };
    let holder = Position {
        file: member.file.clone(),
        line: holder.symbol.line,
        column: holder.symbol.column,
    };
    let mut files = Vec::new();
    let usages = project.engine.usages(&holder, project.cancel)?;
    add_new(&mut files, usages.into_iter().map(|usage| usage.file));
    Ok(files)
}

fn first_line(file: PathBuf) -> Location {
    Location {
        file,
        line: 1,
        column: 1,
    }
}
