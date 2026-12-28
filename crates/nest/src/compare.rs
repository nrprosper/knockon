//! What an edit takes away from an app.

use std::collections::{HashMap, HashSet};

use knockon_protocol::{LostRoute, MissingProvider, NestRoute};

use crate::Nest;
use crate::scope::{Answer, Need};

impl Nest {
    /// What Nest can't create when the app starts. Only what is certain.
    pub fn missing(&self) -> Vec<MissingProvider> {
        let missing = self.needs.iter();
        let missing = missing.filter(|need| need.answer == Answer::Missing);
        missing.map(|need| need.wanted.clone()).collect()
    }

    /// What an older version still had, and this one doesn't.
    pub fn missing_since(&self, before: &Self) -> Vec<MissingProvider> {
        let mut answers: HashMap<_, HashSet<Answer>> = HashMap::new();
        for need in &before.needs {
            answers.entry(names(need)).or_default().insert(need.answer);
        }
        let is_new = |need: &&Need| {
            let had = |answer| {
                let answers = answers.get(&names(need));
                answers.is_some_and(|answers| answers.contains(&answer))
            };
            match need.answer {
                Answer::Missing => !had(Answer::Missing),
                // A library that wasn't needed before doesn't have it now either.
                Answer::Library => had(Answer::Found),
                Answer::Found | Answer::Unknown => false,
            }
        };
        let missing = self.needs.iter().filter(is_new);
        missing.map(|need| need.wanted.clone()).collect()
    }

    /// Routes that are gone, or have fewer guards than before.
    pub fn lost_since(&self, before: &Self) -> Vec<LostRoute> {
        // Routes can be hidden behind something that can't be read any more.
        if self.is_partial && !before.is_partial {
            return Vec::new();
        }
        let started = |nest: &Self| -> Vec<NestRoute> {
            let routes = nest.routes.iter().filter(|route| route.in_app);
            routes.cloned().collect()
        };
        let now = started(self);
        let mut lost = Vec::new();
        for route in started(before) {
            let mut same = now.iter().filter(|other| is_same(other, &route));
            let guards = match same.next() {
                Some(found) => {
                    let has = |name: &String| found.guards.iter().any(|guard| guard.name == *name);
                    let names = route.guards.iter().map(|guard| guard.name.clone());
                    let gone: Vec<_> = names.filter(|name| !has(name)).collect();
                    if gone.is_empty() {
                        continue;
                    }
                    gone
                }
                None => Vec::new(),
            };
            let handler = self
                .routes
                .iter()
                .find(|other| other.handler == route.handler);
            lost.push(LostRoute {
                location: handler.map_or(route.location, |handler| handler.location.clone()),
                method: route.method,
                path: route.path,
                handler: route.handler,
                guards,
            });
        }
        lost
    }
}

fn names(need: &Need) -> [&str; 3] {
    let wanted = &need.wanted;
    [&wanted.class, &wanted.needs, &wanted.module]
}

/// Whether a client can't tell two routes apart. Names of parameters don't matter.
fn is_same(one: &NestRoute, other: &NestRoute) -> bool {
    let parts = |path: &str| -> Vec<String> {
        let parts = path.split('/');
        let parts = parts.map(|part| if part.starts_with(':') { ":" } else { part });
        parts.map(str::to_owned).collect()
    };
    one.method == other.method && parts(&one.path) == parts(&other.path)
}
