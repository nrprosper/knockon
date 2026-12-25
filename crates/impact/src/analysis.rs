use std::collections::HashSet;
use std::path::{Path, PathBuf};

use knockon_engine::{Cancel, CodeEngine, EngineError, Version};
use knockon_git::{Edits, Repository, Scope};
use knockon_protocol::{AffectedTest, ImpactPage, ImpactScope, NewProblem, Problem, Usage};

use crate::changes::{Change, EditedFile};
use crate::error::ImpactError;
use crate::files::{is_code, that_mention};
use crate::lines::nearest;
use crate::problems::Checker;
use crate::reach::{Explorer, Span};
use crate::source::Source;
use crate::versions;

const PAGE: usize = 200;
/// How many files are checked before the results so far are sent.
const BATCH: usize = 25;
const MAX_FILES: usize = 1500;

/// Compares the edited code with its old version, and reports in parts what it finds.
pub fn analyse(
    engine: &dyn CodeEngine,
    repository: &Repository,
    scope: ImpactScope,
    cancel: &Cancel,
    respond: &dyn Fn(ImpactPage),
) -> Result<(), ImpactError> {
    let root = repository.root();
    let edits = repository.edits(git_scope(scope), &is_code)?;
    let (before, now) = if scope == ImpactScope::Staged {
        let all = repository.edits(Scope::Uncommitted, &is_code)?;
        let now = versions::staged(repository)?;
        (versions::before(root, &all), Some(now))
    } else {
        (versions::before(root, &edits), None)
    };
    let files = read(engine, repository, &edits, now.as_ref(), cancel)?;
    let (mut changes, mut tests) = (Vec::new(), Vec::new());
    for file in &files {
        let found = file.changes();
        changes.extend(found.symbols);
        tests.extend(found.tests);
    }
    for (id, change) in (0..).zip(&mut changes) {
        change.symbol.id = id;
    }
    let mut progress = Progress {
        done: 0,
        total: count(changes.len() + files.len()),
        respond,
    };
    progress.send(ImpactPage {
        base: edits.base.clone(),
        changes: changes.iter().map(|change| change.symbol.clone()).collect(),
        tests,
        skipped: edits.skipped,
        ..ImpactPage::default()
    });

    let mut explorer = Explorer::new(engine, cancel);
    let mut spans = Vec::with_capacity(changes.len());
    for change in &changes {
        spans.push(follow(&mut explorer, change, &progress)?);
        progress.done += 1;
        progress.send(ImpactPage::default());
    }

    let checker = Checker::new(engine, cancel, root, &edits, before, now);
    let gone = changes
        .iter()
        .flat_map(|change| change.gone.clone())
        .collect();
    let mentions = that_mention(repository, &gone, &edits, &files)?;
    let mut waiting = in_order(&files, &spans, mentions);
    let is_partial = explorer.is_exhausted() || waiting.len() > MAX_FILES;
    waiting.truncate(MAX_FILES);
    progress.total = progress.done + count(waiting.len());
    // The edited files themselves are the most interesting.
    let (edited, others) = waiting.split_at(files.len().min(waiting.len()));
    let mut broken = vec![Vec::new(); changes.len()];
    for batch in edited.chunks(BATCH).chain(others.chunks(BATCH)) {
        let found = checker.new_problems(batch)?;
        let found = found.into_iter().map(|problem| {
            let changes = causes(&problem, &changes, &spans);
            let problem = on_disk(problem, &files);
            NewProblem { problem, changes }
        });
        progress.done += count(batch.len());
        let problems: Vec<_> = found.collect();
        for problem in &problems {
            let is_gone = |id: &&u32| changes[**id as usize].position.is_none();
            for id in problem.changes.iter().filter(is_gone) {
                broken[*id as usize].push(problem.problem.start.clone());
            }
        }
        progress.send(ImpactPage {
            problems,
            ..ImpactPage::default()
        });
    }
    // Nothing uses a removed symbol any more, so its tests are those that run the broken code.
    for (id, places) in (0..).zip(&broken) {
        let reach = explorer.follow_places(places)?;
        send_tests(id, reach.tests, &progress);
    }
    progress.send(ImpactPage {
        is_partial,
        last: true,
        ..ImpactPage::default()
    });
    Ok(())
}

struct Progress<'a> {
    done: u32,
    total: u32,
    respond: &'a dyn Fn(ImpactPage),
}

impl Progress<'_> {
    fn send(&self, page: ImpactPage) {
        (self.respond)(ImpactPage {
            done: self.done,
            total: self.total,
            ..page
        });
    }
}

fn read(
    engine: &dyn CodeEngine,
    repository: &Repository,
    edits: &Edits,
    now: Option<&Version>,
    cancel: &Cancel,
) -> Result<Vec<EditedFile>, ImpactError> {
    let root = repository.root();
    let mut files = Vec::with_capacity(edits.files.len());
    let mut texts: Vec<(&Path, &str)> = Vec::new();
    for edit in &edits.files {
        let path = root.join(&edit.path);
        let differs = now.is_some_and(|now| now.texts.contains_key(&path));
        let mut file = EditedFile {
            old_path: edit.old_path.as_ref().map(|path| root.join(path)),
            replaced: edit.replaced.clone(),
            ..EditedFile::default()
        };
        if let Some(old) = &edit.old {
            texts.push((edit.old_path.as_ref().unwrap_or(&edit.path), old));
        }
        if let Some(new) = &edit.new {
            let on_disk = if path.is_file() {
                engine.declarations(&path, cancel)?
            } else {
                Vec::new()
            };
            if differs {
                texts.push((&edit.path, new));
                let text = std::fs::read(&path).unwrap_or_default();
                let text = String::from_utf8_lossy(&text).into_owned();
                file.disk = Some(Source::new(text, on_disk));
                file.unstaged = repository.unstaged_lines(&edit.path)?;
            } else {
                file.new = Some(Source::new(new.clone(), on_disk));
            }
        }
        file.path = path;
        files.push(file);
    }
    let mut found = engine.declarations_in(&texts, cancel)?.into_iter();
    for (file, edit) in files.iter_mut().zip(&edits.files) {
        if let Some(old) = &edit.old {
            file.old = Some(Source::new(old.clone(), found.next().unwrap_or_default()));
        }
        if let (Some(new), None) = (&edit.new, &file.new) {
            file.new = Some(Source::new(new.clone(), found.next().unwrap_or_default()));
        }
    }
    Ok(files)
}

fn follow(
    explorer: &mut Explorer<'_>,
    change: &Change,
    progress: &Progress<'_>,
) -> Result<Vec<Span>, EngineError> {
    let id = change.symbol.id;
    let mut spans = Vec::new();
    if let Some(position) = &change.position {
        let reach = explorer.follow(position)?;
        for usages in reach.direct.chunks(PAGE) {
            let usages = usages.iter().cloned();
            progress.send(ImpactPage {
                usages: usages
                    .map(|location| Usage {
                        change: id,
                        location,
                    })
                    .collect(),
                ..ImpactPage::default()
            });
        }
        send_tests(id, reach.tests, progress);
        spans = reach.spans;
    }
    // When a type gets another shape, code can break that never says the name of the member.
    if let Some(holder) = &change.holder {
        let further = explorer.follow(holder)?.spans.into_iter();
        spans.extend(further.map(|span| Span {
            distance: span.distance + 1,
            ..span
        }));
    }
    Ok(spans)
}

fn send_tests(change: u32, mut tests: Vec<AffectedTest>, progress: &Progress<'_>) {
    for test in &mut tests {
        test.change = Some(change);
    }
    for tests in tests.chunks(PAGE) {
        progress.send(ImpactPage {
            tests: tests.to_vec(),
            ..ImpactPage::default()
        });
    }
}

/// Lists the files to check: the edited ones, then those that depend on them, the closest first.
fn in_order(files: &[EditedFile], spans: &[Vec<Span>], mentions: Vec<PathBuf>) -> Vec<PathBuf> {
    let mut spans: Vec<_> = spans.iter().flatten().collect();
    spans.sort_by_key(|span| span.distance);
    let edited = files.iter().map(|file| file.path.clone());
    let reached = spans.into_iter().map(|span| span.file.clone());
    let mut seen = HashSet::new();
    let all = edited.chain(reached).chain(mentions);
    all.filter(|file| seen.insert(file.clone())).collect()
}

/// Finds the changes that are closest to an error.
fn causes(problem: &Problem, changes: &[Change], spans: &[Vec<Span>]) -> Vec<u32> {
    let (file, line) = (&problem.start.file, problem.start.line);
    let distance = |change: &Change, spans: &[Span]| {
        let is_inside = change.file == *file && change.lines.contains(&line);
        let is_named = |name: &String| problem.message.contains(&format!("'{name}'"));
        if is_inside || change.gone.iter().any(is_named) {
            return Some(0);
        }
        let around = spans
            .iter()
            .filter(|span| span.file == *file && span.lines.contains(&line));
        around.map(|span| span.distance).min()
    };
    let distances: Vec<_> = changes
        .iter()
        .zip(spans)
        .filter_map(|(change, spans)| Some((distance(change, spans)?, change.symbol.id)))
        .collect();
    let closest = distances.iter().map(|(distance, _)| *distance).min();
    let causes = distances.into_iter();
    causes
        .filter(|(distance, _)| Some(*distance) == closest)
        .map(|(_, id)| id)
        .collect()
}

// Staged code can have other line numbers than the file that opens.
fn on_disk(mut problem: Problem, files: &[EditedFile]) -> Problem {
    let edited = files.iter().find(|file| file.path == problem.start.file);
    if let Some(file) = edited.filter(|file| !file.unstaged.is_empty()) {
        let height = problem.end_line - problem.start.line;
        problem.start.line = nearest(&file.unstaged, problem.start.line);
        problem.end_line = problem.start.line + height;
    }
    problem
}

fn git_scope(scope: ImpactScope) -> Scope {
    match scope {
        ImpactScope::Uncommitted => Scope::Uncommitted,
        ImpactScope::Staged => Scope::Staged,
        ImpactScope::Branch => Scope::Branch,
    }
}

fn count(length: usize) -> u32 {
    u32::try_from(length).unwrap_or(u32::MAX)
}
