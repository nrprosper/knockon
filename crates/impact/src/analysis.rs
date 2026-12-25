use std::collections::{BTreeSet, HashSet};
use std::path::PathBuf;
use std::thread::{self, ScopedJoinHandle};

use knockon_engine::{Cancel, CodeEngine, EngineError, Version};
use knockon_git::{Edits, Repository, Scope};
use knockon_protocol::{
    AffectedRoute, AffectedTest, EditKind, ImpactPage, ImpactScope, Location, LostRoute,
    MissingProvider, NestRoute, NewProblem, Problem, SymbolKind, Usage,
};

use crate::changes::{Change, EditedFile};
use crate::error::ImpactError;
use crate::files::{importers, is_code, that_mention};
use crate::lines::nearest;
use crate::nest::{self, Nests};
use crate::packages::unseen;
use crate::problems::Checker;
use crate::reach::{Explorer, Span, Walk};
use crate::read::read;
use crate::requests::Requests;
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
        (
            versions::before(root, &all),
            Some(versions::staged(repository)?),
        )
    } else {
        (versions::before(root, &edits), None)
    };
    let compared = Compared {
        engine,
        repository,
        before: &before,
        now: now.as_ref(),
        cancel,
    };
    // Reading the app takes a while, so it happens beside everything else.
    thread::scope(|scope| {
        let paths = nest::paths_of(root, &edits);
        let nest = scope.spawn(move || Nests::read(&compared, &paths));
        follow(&compared, &edits, nest, respond)
    })
}

/// Two versions of a project.
#[derive(Clone, Copy)]
pub struct Compared<'a> {
    pub engine: &'a dyn CodeEngine,
    pub repository: &'a Repository,
    pub before: &'a Version,
    pub now: Option<&'a Version>,
    pub cancel: &'a Cancel,
}

fn follow(
    compared: &Compared<'_>,
    edits: &Edits,
    nest: ScopedJoinHandle<'_, Result<Nests, ImpactError>>,
    respond: &dyn Fn(ImpactPage),
) -> Result<(), ImpactError> {
    let Compared {
        engine,
        repository,
        before,
        now,
        cancel,
    } = *compared;
    let root = repository.root();
    let files = read(engine, repository, edits, now, cancel)?;
    let (mut changes, mut tests) = (Vec::new(), Vec::new());
    for file in &files {
        let found = file.changes();
        changes.extend(found.symbols);
        tests.extend(found.tests);
    }
    for (id, change) in (0..).zip(&mut changes) {
        change.symbol.id = id;
    }
    let mut run = Run {
        files: &files,
        changes: &changes,
        checker: Checker::new(engine, cancel, root, edits, before, now),
        spans: vec![Vec::new(); changes.len()],
        direct: vec![Vec::new(); changes.len()],
        checked: HashSet::new(),
        done: 0,
        total: count(changes.len() + files.len()),
        respond,
    };
    run.send(ImpactPage {
        base: edits.base.clone(),
        changes: changes.iter().map(|change| change.symbol.clone()).collect(),
        tests,
        skipped: edits.skipped,
        ..ImpactPage::default()
    });
    let old_usages = find_old_usages(engine, repository, before, &changes, cancel)?;
    let is_harmless = compare_types(engine, before, now, &changes, cancel)?;
    let mut explorer = Explorer::new(engine, cancel);
    let mut walks = Vec::with_capacity(changes.len());
    for ((change, old_usages), is_harmless) in changes.iter().zip(old_usages).zip(is_harmless) {
        let old_usages = old_usages
            .into_iter()
            .filter_map(|usage| run.checker.follow(usage))
            .map(|usage| run.on_disk(usage));
        let old_usages: Vec<_> = old_usages.collect();
        let mut walk = explorer.start_at(&old_usages)?;
        if let Some(position) = &change.position {
            walk.join(explorer.start(position)?);
        }
        let holder = change.holder.as_ref().filter(|_| !is_harmless);
        let holder_walk = match holder {
            Some(holder) => explorer.start(&holder.position)?,
            None => Walk::default(),
        };
        run.send_usages(change.symbol.id, &walk.direct);
        run.direct[change.symbol.id as usize].clone_from(&walk.direct);
        run.add_spans(change, &walk, 0);
        run.add_spans(change, &holder_walk, 1);
        run.done += 1;
        run.send(ImpactPage::default());
        walks.push((walk, holder_walk, is_harmless));
    }
    // The edited files themselves come first.
    run.check(files.iter().map(|file| file.path.clone()).collect())?;
    let mut waiting = importers(repository, edits, &files)?;
    waiting.extend(run.reached(&walks));
    run.check(waiting)?;

    let nest = nest.join().unwrap_or(Err(EngineError::Stopped.into()))?;
    let missing = nest.missing().into_iter().map(|missing| MissingProvider {
        location: run.on_disk(missing.location),
        ..missing
    });
    let lost_routes = nest.lost_routes().into_iter().map(|route| LostRoute {
        location: run.on_disk(route.location),
        ..route
    });
    run.send(ImpactPage {
        missing: missing.collect(),
        lost_routes: lost_routes.collect(),
        ..ImpactPage::default()
    });
    let routes = nest.now.routes.iter().cloned().map(|route| NestRoute {
        location: run.on_disk(route.location),
        ..route
    });
    let routes: Vec<_> = routes.collect();
    let mut requests = Requests::new(compared);

    for (change, (walk, holder_walk, is_harmless)) in changes.iter().zip(&mut walks) {
        explorer.finish(walk)?;
        run.send_tests(change.symbol.id, &walk.tests);
        // A field changes every answer that has its type, even where nobody reads it.
        let is_field = change.symbol.kind == SymbolKind::Property && !*is_harmless;
        let through = holder_walk.seen.iter().filter(|_| is_field);
        let seen: Vec<_> = walk.seen.iter().chain(through).cloned().collect();
        let reached = nest::reached(&routes, change, &seen, &mut explorer)?;
        run.send_routes(change.symbol.id, &reached);
        let mut tests = requests.tests_of(&reached, &mut explorer)?;
        tests.retain(|test| !walk.tests.contains(test));
        run.send_tests(change.symbol.id, &tests);
        let is_closed = change
            .holder
            .as_ref()
            .is_some_and(|holder| holder.is_closed);
        if !*is_harmless && !is_closed {
            explorer.finish(holder_walk)?;
        }
        run.add_spans(change, walk, 0);
        run.add_spans(change, holder_walk, 1);
    }
    let mut waiting = run.reached(&walks);
    let is_partial = explorer.is_exhausted() || waiting.len() > MAX_FILES;
    waiting.truncate(MAX_FILES);
    run.check(waiting)?;
    let is_noticed = |(change, walk): &(&Change, &(Walk, Walk, bool))| {
        !walk.2 && (change.symbol.edit != EditKind::Added || change.holder.is_some())
    };
    let noticed = changes.iter().zip(&walks).filter(is_noticed);
    let edited: Vec<_> = noticed.map(|(change, _)| change.file.clone()).collect();
    run.send(ImpactPage {
        unseen_packages: unseen(engine, repository, &edited, cancel)?,
        is_partial,
        last: true,
        ..ImpactPage::default()
    });
    Ok(())
}

/// Finds where the names that are gone were used, and still may be.
fn find_old_usages(
    engine: &dyn CodeEngine,
    repository: &Repository,
    before: &Version,
    changes: &[Change],
    cancel: &Cancel,
) -> Result<Vec<Vec<Location>>, ImpactError> {
    let names: BTreeSet<_> = changes
        .iter()
        .flat_map(|change| change.gone_names.clone())
        .collect();
    let mut found = vec![Vec::new(); changes.len()];
    if names.is_empty() {
        return Ok(found);
    }
    let among = that_mention(repository, &names)?;
    let places: Vec<_> = changes
        .iter()
        .flat_map(|change| change.gone.clone())
        .collect();
    let mut usages = engine
        .usages_in(before, &places, &among, cancel)?
        .into_iter();
    for (change, found) in changes.iter().zip(&mut found) {
        for _ in &change.gone {
            found.extend(usages.next().unwrap_or_default());
        }
    }
    Ok(found)
}

/// Tells which changes nobody else can notice, because the type is still the same.
fn compare_types(
    engine: &dyn CodeEngine,
    before: &Version,
    now: Option<&Version>,
    changes: &[Change],
    cancel: &Cancel,
) -> Result<Vec<bool>, ImpactError> {
    let ask = |version: &Version, which: usize| {
        let places = changes.iter().filter_map(|change| change.types.as_ref());
        let places: Vec<_> = places.map(|types| types[which].clone()).collect();
        if places.is_empty() {
            return Ok(Vec::new());
        }
        engine.types_in(version, &places, cancel)
    };
    let old = ask(before, 0)?;
    let new = ask(now.unwrap_or(&Version::default()), 1)?;
    let mut is_same = old
        .into_iter()
        .zip(new)
        .map(|(old, new)| old.is_some() && old == new);
    let is_harmless = changes.iter().map(|change| match change.types {
        Some(_) => is_same.next().unwrap_or(false) && change.gone.is_empty(),
        // Something new outside a type has no users that could break.
        None => change.symbol.edit == EditKind::Added && change.holder.is_none(),
    });
    Ok(is_harmless.collect())
}

/// The state of one analysis.
struct Run<'a> {
    files: &'a [EditedFile],
    changes: &'a [Change],
    checker: Checker<'a>,
    spans: Vec<Vec<Span>>,
    direct: Vec<Vec<Location>>,
    checked: HashSet<PathBuf>,
    done: u32,
    total: u32,
    respond: &'a dyn Fn(ImpactPage),
}

impl Run<'_> {
    fn send(&self, page: ImpactPage) {
        (self.respond)(ImpactPage {
            done: self.done,
            total: self.total,
            ..page
        });
    }

    fn send_usages(&self, change: u32, places: &[Location]) {
        for places in places.chunks(PAGE) {
            let usages = places.iter().cloned();
            let usages = usages.map(|location| Usage { change, location });
            self.send(ImpactPage {
                usages: usages.collect(),
                ..ImpactPage::default()
            });
        }
    }

    fn send_tests(&self, change: u32, tests: &[AffectedTest]) {
        for tests in tests.chunks(PAGE) {
            let tests = tests.iter().cloned().map(|test| AffectedTest {
                change: Some(change),
                ..test
            });
            self.send(ImpactPage {
                tests: tests.collect(),
                ..ImpactPage::default()
            });
        }
    }

    fn send_routes(&self, change: u32, routes: &[&NestRoute]) {
        for routes in routes.chunks(PAGE) {
            let routes = routes.iter().map(|route| AffectedRoute {
                change,
                method: route.method.clone(),
                path: route.path.clone(),
                handler: route.handler.clone(),
                location: route.location.clone(),
            });
            self.send(ImpactPage {
                routes: routes.collect(),
                ..ImpactPage::default()
            });
        }
    }

    fn add_spans(&mut self, change: &Change, walk: &Walk, further: u32) {
        let spans = walk.spans.iter().cloned().map(|span| Span {
            distance: span.distance + further,
            ..span
        });
        self.spans[change.symbol.id as usize].extend(spans);
    }

    /// Files that may break, the closest first.
    fn reached(&self, walks: &[(Walk, Walk, bool)]) -> Vec<PathBuf> {
        let harmful = walks.iter().filter(|(.., is_harmless)| !is_harmless);
        let mut spans: Vec<_> = harmful
            .flat_map(|(walk, holder_walk, _)| walk.spans.iter().chain(&holder_walk.spans))
            .collect();
        spans.sort_by_key(|span| span.distance);
        let mut seen = HashSet::new();
        spans
            .into_iter()
            .filter(|span| !self.checked.contains(&span.file) && seen.insert(&span.file))
            .map(|span| span.file.clone())
            .collect()
    }

    fn check(&mut self, mut files: Vec<PathBuf>) -> Result<(), ImpactError> {
        files.retain(|file| self.checked.insert(file.clone()));
        self.total = self.total.max(self.done + count(files.len()));
        for batch in files.chunks(BATCH) {
            let found = self.checker.new_problems(batch)?.into_iter();
            let problems = found.map(|problem| NewProblem {
                changes: self.causes(&problem),
                problem: self.move_to_disk(problem),
            });
            let problems = problems.collect();
            self.done += count(batch.len());
            self.send(ImpactPage {
                problems,
                ..ImpactPage::default()
            });
        }
        Ok(())
    }

    /// Finds the changes that are closest to an error.
    fn causes(&self, problem: &Problem) -> Vec<u32> {
        let (file, line) = (&problem.start.file, problem.start.line);
        let distance = |change: &Change, spans: &[Span]| {
            let is_inside = change.file == *file && change.lines.contains(&line);
            let is_named = |name: &String| problem.message.contains(&format!("'{name}'"));
            let is_changed = change.symbol.edit == EditKind::Changed;
            let is_about = (!is_changed && is_named(&change.symbol.name))
                || change.gone_names.iter().any(is_named);
            let mut direct = self.direct[change.symbol.id as usize].iter();
            if is_inside || is_about || direct.any(|usage| covers(problem, usage)) {
                return Some(0);
            }
            let around = spans
                .iter()
                .filter(|span| span.file == *file && span.lines.contains(&line));
            around.map(|span| span.distance).min()
        };
        let distances: Vec<_> = self
            .changes
            .iter()
            .zip(&self.spans)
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
    fn on_disk(&self, mut place: Location) -> Location {
        let edited = self.files.iter().find(|file| file.path == place.file);
        if let Some(file) = edited {
            place.line = nearest(&file.unstaged, place.line);
        }
        place
    }

    fn move_to_disk(&self, mut problem: Problem) -> Problem {
        let height = problem.end_line - problem.start.line;
        problem.start = self.on_disk(problem.start);
        problem.end_line = problem.start.line + height;
        problem
    }
}

/// Whether the marked code of an error holds a place.
fn covers(problem: &Problem, place: &Location) -> bool {
    let at = (place.line, place.column);
    place.file == problem.start.file
        && (problem.start.line, problem.start.column) <= at
        && at < (problem.end_line, problem.end_column)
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
