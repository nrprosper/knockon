use std::fs;
use std::panic::resume_unwind;
use std::path::{Path, PathBuf};
use std::thread;

use crate::draft::Draft;
use crate::error::{Result, refuse};
use crate::paths::{shortened, tidy};
use crate::plan::{Move, Plan};
use crate::project::{Project, is_code};
use crate::specifiers;

/// Plans another place for a file or a folder, and updates every path that leads there.
pub fn move_file(project: Project<'_>, from: &Path, to: &Path) -> Result<Plan> {
    let from = tidy(&project.root().join(from));
    let mut to = tidy(&project.root().join(to));
    if from.is_file() && to.is_dir() {
        to.push(from.file_name().unwrap_or_default());
    }
    check(project, &from, &to)?;
    let mut files = Vec::new();
    list(&from, &mut files)?;
    let named = |name: &str| {
        files
            .iter()
            .any(|file| file.file_name().is_some_and(|n| n == name))
    };
    if from.is_dir() && (named("tsconfig.json") || named("package.json")) {
        return refuse("This folder is a project of its own, and those can't be moved yet");
    }
    let moved = Move {
        from,
        to,
        files,
        made: Vec::new(),
    };
    let mut draft = Draft::new(project);
    // Both take a while in a large project.
    let (edits, candidates) = thread::scope(|scope| {
        let candidates = scope.spawn(|| specifiers::candidates(project, &moved));
        let engine = project.engine;
        let edits = engine.move_file(&moved.from, &moved.to, project.cancel);
        let candidates = candidates
            .join()
            .unwrap_or_else(|panic| resume_unwind(panic));
        (edits, candidates)
    });
    let (edits, candidates) = (edits?, candidates?);
    // The engine also suggests edits to libraries, where nothing leads to these files.
    for edit in edits.iter().filter(|edit| project.owns(&edit.start.file)) {
        let file = &edit.start.file;
        let text = draft.text(file)?;
        let start = text.at(edit.start.line, edit.start.column);
        let end = text.at(edit.end_line, edit.end_column);
        let range = start.zip(end).filter(|(start, end)| start < end);
        let is_path =
            |(start, _): &(usize, usize)| text.slice(0..*start).ends_with(['\'', '"', '`']);
        let Some((start, end)) = range.filter(is_path) else {
            let short = project.short(file);
            return refuse(format!("{short} is being read again. Try once more"));
        };
        let old = text.slice(start..end);
        // TypeScript only accepts such a path with its dot.
        let new = if old.starts_with("./") && !edit.text.starts_with('.') {
            format!("./{}", edit.text)
        } else {
            edit.text.clone()
        };
        let new = keep_alias(&moved, old).unwrap_or(new);
        if new != old {
            draft.replace(file, start..end, new)?;
        }
    }
    specifiers::fix(project, &mut draft, &moved, &candidates)?;
    specifiers::note_mentions(project, &mut draft, &moved, &candidates)?;
    let (from, to) = (project.short(&moved.from), project.short(&moved.to));
    let mut plan = Plan::new(format!("Move {from} to {to}"));
    (plan.files, plan.notes) = draft.finish();
    plan.moved = Some(moved);
    Ok(plan)
}

// `@common/money` stays with `@common`, as long as the file stays in the folder behind it.
fn keep_alias(moved: &Move, old: &str) -> Option<String> {
    if old.starts_with('.') {
        return None;
    }
    let names: Vec<_> = old.split('/').collect();
    let shared = |file: &PathBuf| {
        let path = shortened(file, old);
        let own = path.iter().rev();
        let same = names.iter().rev().zip(own);
        same.take_while(|(name, own)| *own == **name).count()
    };
    let file = moved.files.iter().max_by_key(|file| shared(file))?;
    let count = shared(file);
    let path = shortened(file, old);
    let folder = path.ancestors().nth(count).filter(|_| count > 0)?;
    let new = shortened(&moved.follow(file), old);
    let rest = new.strip_prefix(folder).ok()?.to_str()?;
    let alias = &names[..names.len() - count];
    Some([alias, &[rest]].concat().join("/"))
}

fn check(project: Project<'_>, from: &Path, to: &Path) -> Result<()> {
    let short = |file| project.short(file);
    if !from.exists() || from == project.root() {
        return refuse(format!("{} can't be moved", short(from)));
    }
    for path in [from, to] {
        if !project.owns(path) {
            let path = short(path);
            return refuse(format!("{path} isn't part of the project's own code"));
        }
    }
    if from == to {
        return refuse("It is already there");
    }
    if fs::symlink_metadata(to).is_ok() {
        return refuse(format!("{} already exists", short(to)));
    }
    if to.starts_with(from) {
        return refuse("A folder can't be moved into itself");
    }
    if from.is_file() && from.extension() != to.extension() && (is_code(from) || is_code(to)) {
        return refuse("The new name needs the same ending as the old one");
    }
    Ok(())
}

fn list(path: &Path, files: &mut Vec<PathBuf>) -> Result<()> {
    if !fs::symlink_metadata(path)?.is_dir() {
        files.push(path.to_owned());
        return Ok(());
    }
    let mut entries: Vec<_> = fs::read_dir(path)?.collect::<std::io::Result<_>>()?;
    entries.sort_by_key(fs::DirEntry::file_name);
    entries
        .iter()
        .try_for_each(|entry| list(&entry.path(), files))
}
