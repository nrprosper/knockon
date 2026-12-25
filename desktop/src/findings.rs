use std::path::Path;

use knockon_protocol::{ChangedSymbol, ImpactPage, Location};

/// What a set of edits breaks and reaches, as rows to look through.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Findings {
    pub groups: Vec<Group>,
    /// How many rows are something that broke.
    pub broken: usize,
    pub limits: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Group {
    pub title: &'static str,
    pub about: About,
    pub rows: Vec<Row>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum About {
    /// Something that worked before the edits.
    Broken,
    Routes,
    Tests,
}

impl Group {
    pub fn is_broken(&self) -> bool {
        self.about == About::Broken
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub text: String,
    pub note: String,
    pub file: String,
    /// Starts at 1.
    pub line: usize,
}

impl Findings {
    pub fn new(impact: &ImpactPage, root: &Path) -> Self {
        let row = |text: String, note: String, at: &Location| Row {
            text,
            note,
            file: shorten(&at.file, root),
            line: at.line as usize,
        };
        let because = |ids: &[u32]| {
            let changes = impact.changes.iter();
            let causes = changes.filter(|change| ids.contains(&change.id));
            let causes: Vec<_> = causes.map(name).collect();
            match causes.as_slice() {
                [] => String::new(),
                causes => format!("because of {}", causes.join(", ")),
            }
        };
        let errors = impact.problems.iter().map(|new| {
            let problem = &new.problem;
            let message = problem.message.lines().next().unwrap_or_default();
            row(message.to_owned(), because(&new.changes), &problem.start)
        });
        let missing = impact.missing.iter().map(|missing| {
            let text = format!("{} for {}", missing.needs, missing.class);
            row(text, format!("in {}", missing.module), &missing.location)
        });
        let lost = |is_gone: bool| {
            let routes = impact.lost_routes.iter();
            let routes = routes.filter(move |lost| lost.guards.is_empty() == is_gone);
            routes.map(move |lost| {
                let note = match lost.guards.as_slice() {
                    [] => lost.handler.clone(),
                    guards => format!("without {}", guards.join(", ")),
                };
                row(
                    format!("{} {}", lost.method, lost.path),
                    note,
                    &lost.location,
                )
            })
        };
        let routes = impact.routes.iter().map(|route| {
            let text = format!("{} {}", route.method, route.path);
            row(text, route.handler.clone(), &route.location)
        });
        let tests = impact.tests.iter();
        let tests = tests.map(|test| row(test.name.clone(), String::new(), &test.location));

        let mut found = Self::default();
        found.add("New errors", About::Broken, errors);
        found.add("Nest can't start without", About::Broken, missing);
        found.add("Routes that are gone", About::Broken, lost(true));
        found.add("Routes that lost a guard", About::Broken, lost(false));
        found.add("Routes that run a change", About::Routes, routes);
        found.add("Tests that run a change", About::Tests, tests);
        if impact.is_partial {
            let limit = "The change reaches further than was followed, so there can be more.";
            found.limits.push(limit.to_owned());
        }
        if !impact.unseen_packages.is_empty() {
            let packages = impact.unseen_packages.join(", ");
            found
                .limits
                .push(format!("Other packages see the last build of {packages}."));
        }
        found
    }

    fn add(&mut self, title: &'static str, about: About, rows: impl Iterator<Item = Row>) {
        let mut rows: Vec<_> = rows.collect();
        rows.sort_by(|one, other| (&one.file, one.line).cmp(&(&other.file, other.line)));
        // Several changes often reach the same one.
        rows.dedup();
        if rows.is_empty() {
            return;
        }
        if about == About::Broken {
            self.broken += rows.len();
        }
        self.groups.push(Group { title, about, rows });
    }

    pub fn errors(&self) -> impl Iterator<Item = &Row> {
        let broken = self.groups.iter().filter(|group| group.is_broken());
        broken.flat_map(|group| &group.rows)
    }
}

fn shorten(file: &Path, root: &Path) -> String {
    let file = file.strip_prefix(root).unwrap_or(file);
    file.to_string_lossy().into_owned()
}

fn name(change: &ChangedSymbol) -> String {
    match &change.container {
        Some(container) => format!("{container}.{}", change.name),
        None => change.name.clone(),
    }
}

#[cfg(test)]
mod tests {
    use knockon_protocol::{AffectedRoute, LostRoute, NewProblem, Problem};

    use super::*;

    fn at(file: &str, line: u32) -> Location {
        Location {
            file: format!("/p/{file}").into(),
            line,
            column: 0,
        }
    }

    #[test]
    fn broken_things_come_first_and_repeats_are_left_out() {
        let route = |change| AffectedRoute {
            change,
            method: "GET".to_owned(),
            path: "/a".to_owned(),
            handler: "A.a".to_owned(),
            location: at("a.ts", 4),
        };
        let lost = |guards: &[&str]| LostRoute {
            method: "PUT".to_owned(),
            path: "/b".to_owned(),
            handler: "B.b".to_owned(),
            location: at("b.ts", 0),
            guards: guards.iter().map(ToString::to_string).collect(),
        };
        let problem = |line| NewProblem {
            problem: Problem {
                start: at("c.ts", line),
                end_line: line,
                end_column: 1,
                code: 2345,
                message: "first\nsecond".to_owned(),
            },
            changes: vec![],
        };
        let impact = ImpactPage {
            routes: vec![route(1), route(2)],
            lost_routes: vec![lost(&[]), lost(&["AuthGuard"])],
            problems: vec![problem(9), problem(2)],
            ..ImpactPage::default()
        };
        let found = Findings::new(&impact, Path::new("/p"));
        let titles: Vec<_> = found.groups.iter().map(|group| group.title).collect();
        assert_eq!(
            titles,
            [
                "New errors",
                "Routes that are gone",
                "Routes that lost a guard",
                "Routes that run a change"
            ]
        );
        assert_eq!(found.broken, 4);
        let lines: Vec<_> = found.groups[0].rows.iter().map(|row| row.line).collect();
        assert_eq!(lines, [2, 9]);
        assert_eq!(found.groups[0].rows[0].text, "first");
        assert_eq!(found.groups[2].rows[0].note, "without AuthGuard");
        assert_eq!(found.groups[3].rows.len(), 1);
        assert_eq!(found.groups[3].rows[0].file, "a.ts");
    }
}
