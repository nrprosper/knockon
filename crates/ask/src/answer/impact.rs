use knockon_protocol::{
    ChangedSymbol, EditKind, ImpactPage, ImpactScope, LostRoute, MissingProvider,
};

use super::problems::write_problem;
use crate::text::{Text, count, kind};

pub fn join(impact: &mut ImpactPage, page: ImpactPage) {
    if !page.base.is_empty() {
        impact.base = page.base;
    }
    impact.changes.extend(page.changes);
    impact.usages.extend(page.usages);
    impact.tests.extend(page.tests);
    impact.problems.extend(page.problems);
    impact.routes.extend(page.routes);
    impact.missing.extend(page.missing);
    impact.lost_routes.extend(page.lost_routes);
    impact.unseen_packages.extend(page.unseen_packages);
    impact.skipped += page.skipped;
    impact.is_partial |= page.is_partial;
    (impact.done, impact.total, impact.last) = (page.done, page.total, page.last);
}

pub fn breaks(impact: &ImpactPage) -> usize {
    impact.problems.len() + impact.missing.len() + impact.lost_routes.len()
}

pub fn write(text: &mut Text, scope: ImpactScope, impact: &ImpactPage) {
    let edits = match scope {
        ImpactScope::Uncommitted => "Edits that aren't committed",
        ImpactScope::Staged => "Staged edits",
        ImpactScope::Branch => "Edits of this branch",
    };
    if impact.changes.is_empty() && breaks(impact) == 0 && impact.tests.is_empty() {
        return text.line(match impact.skipped {
            0 => format!("{edits}: no code has changed"),
            _ => format!("{edits}: no code has changed, only other files"),
        });
    }
    let verdict = match breaks(impact) {
        0 => "break nothing".to_owned(),
        breaks => format!("break {}", count(breaks, "thing")),
    };
    text.line(format!("{edits} {verdict}, compared with {}", impact.base));
    write_changes(text, &impact.changes, impact);
    write_breaks(text, impact);
    if !impact.routes.is_empty() {
        text.title("Routes that run a change");
        // Several changes often reach the same one.
        let mut routes: Vec<_> = impact.routes.iter().collect();
        routes.sort_by_key(|route| (&route.path, &route.method, &route.location));
        routes.dedup_by_key(|route| (&route.path, &route.method, &route.location));
        text.list(&routes, |text, route| {
            let place = text.place(&route.location);
            text.line(format!("  {} {}  {place}", route.method, route.path));
        });
    }
    if !impact.tests.is_empty() {
        text.title("Tests that run a change");
        let mut tests: Vec<_> = impact.tests.iter().collect();
        tests.sort_by_key(|test| &test.location);
        tests.dedup_by_key(|test| &test.location);
        text.list(&tests, |text, test| {
            let place = text.place(&test.location);
            text.line(format!("  {place}  {}", test.name));
        });
    }
    write_limits(text, impact);
}

fn write_changes(text: &mut Text, changes: &[ChangedSymbol], impact: &ImpactPage) {
    if changes.is_empty() {
        return;
    }
    text.title("Changed");
    text.list(changes, |text, change| {
        let edit = match change.edit {
            EditKind::Added => "added",
            EditKind::Changed => "changed",
            EditKind::Removed => "removed",
        };
        let used = impact
            .usages
            .iter()
            .filter(|usage| usage.change == change.id);
        let used = count(used.count(), "usage");
        let place = text.place(&change.location);
        let kind = kind(change.kind);
        text.line(format!("  {edit} {kind} {}  {place}  {used}", name(change)));
    });
}

/// What a set of edits breaks, also when nobody has written them yet.
pub fn write_breaks(text: &mut Text, impact: &ImpactPage) {
    if !impact.problems.is_empty() {
        text.title("New errors");
        text.list(&impact.problems, |text, new| {
            let is_cause = |change: &&ChangedSymbol| new.changes.contains(&change.id);
            let causes: Vec<_> = impact.changes.iter().filter(is_cause).map(name).collect();
            let because = match causes.as_slice() {
                [] => String::new(),
                causes => format!("  (because of {})", causes.join(", ")),
            };
            write_problem(text, &new.problem, &because);
        });
    }
    if !impact.missing.is_empty() {
        text.title("Nest can't start without");
        write_missing(text, &impact.missing);
    }
    let lost = impact.lost_routes.iter();
    let (gone, open): (Vec<_>, Vec<_>) = lost.partition(|lost| lost.guards.is_empty());
    for (title, routes) in [
        ("Routes that are gone", gone),
        ("Routes that lost a guard", open),
    ] {
        if routes.is_empty() {
            continue;
        }
        text.title(title);
        text.list(&routes, |text, lost: &&LostRoute| {
            let place = text.place(&lost.location);
            let guards = match lost.guards.as_slice() {
                [] => String::new(),
                guards => format!("  without {}", guards.join(", ")),
            };
            text.line(format!("  {} {}{guards}  {place}", lost.method, lost.path));
        });
    }
}

pub fn write_missing(text: &mut Text, missing: &[MissingProvider]) {
    text.list(missing, |text, missing| {
        let place = text.place(&missing.location);
        let (needs, class, module) = (&missing.needs, &missing.class, &missing.module);
        text.line(format!("  {needs} for {class} in {module}  {place}"));
    });
}

pub fn write_limits(text: &mut Text, impact: &ImpactPage) {
    if impact.is_partial {
        text.title("The change reaches further than was followed, so there can be more.");
    }
    if !impact.unseen_packages.is_empty() {
        let packages = impact.unseen_packages.join(", ");
        text.title(format!(
            "Other packages see the last build of {packages}, so build it to know what breaks there."
        ));
    }
}

fn name(change: &ChangedSymbol) -> String {
    match &change.container {
        Some(container) => format!("{container}.{}", change.name),
        None => change.name.clone(),
    }
}
