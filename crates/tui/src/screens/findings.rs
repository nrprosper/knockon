use std::collections::HashSet;

use knockon_protocol::{
    AffectedRoute, AffectedTest, ChangedSymbol, ImpactPage, LostRoute, MissingProvider, NewProblem,
    Usage,
};

use crate::text::count;

/// Everything that the daemon found so far about one set of edits.
#[derive(Clone, Debug, Default)]
pub struct Findings {
    pub base: String,
    pub changes: Vec<ChangedSymbol>,
    pub problems: Vec<NewProblem>,
    pub usages: Vec<Usage>,
    pub tests: Vec<AffectedTest>,
    pub routes: Vec<AffectedRoute>,
    pub missing: Vec<MissingProvider>,
    pub lost_routes: Vec<LostRoute>,
    pub skipped: u32,
    pub done: u32,
    pub total: u32,
    pub is_partial: bool,
    /// Packages whose users don't see the edits yet.
    pub unseen_packages: Vec<String>,
    pub is_complete: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Tally {
    pub breaks: usize,
    pub usages: usize,
}

impl Findings {
    pub fn add(&mut self, page: ImpactPage) {
        if !page.base.is_empty() {
            self.base = page.base;
        }
        self.changes.extend(page.changes);
        self.usages.extend(page.usages);
        self.tests.extend(page.tests);
        self.routes.extend(page.routes);
        self.missing.extend(page.missing);
        self.lost_routes.extend(page.lost_routes);
        self.problems.extend(page.problems);
        self.unseen_packages.extend(page.unseen_packages);
        self.skipped += page.skipped;
        (self.done, self.total) = (page.done, page.total);
        self.is_partial |= page.is_partial;
        self.is_complete |= page.last;
    }

    pub fn is_empty(&self) -> bool {
        self.changes.is_empty() && self.problems.is_empty() && self.tests.is_empty()
    }

    pub fn breaks(&self) -> usize {
        self.problems.len() + self.missing.len() + self.lost_routes.len()
    }

    /// Everything that broke, in words.
    pub fn broken(&self) -> Vec<String> {
        let (gone, open): (Vec<_>, Vec<_>) = self
            .lost_routes
            .iter()
            .partition(|lost| lost.guards.is_empty());
        let parts = [
            (self.problems.len(), "new error"),
            (self.missing.len(), "missing provider"),
            (gone.len(), "lost route"),
            (open.len(), "lost guard"),
        ];
        let parts = parts.into_iter().filter(|(number, _)| *number > 0);
        parts.map(|(number, name)| count(number, name)).collect()
    }

    pub fn routes_of(&self, change: Option<u32>) -> impl Iterator<Item = usize> {
        let mut seen = HashSet::new();
        let all = self.routes.iter().enumerate();
        all.filter(move |(_, route)| change.is_none_or(|id| route.change == id))
            .filter(move |(_, route)| seen.insert((&route.method, &route.path)))
            .map(|(index, _)| index)
    }

    /// The errors that a change caused, or all of them.
    pub fn problems_of(&self, change: Option<u32>) -> impl Iterator<Item = usize> {
        let all = self.problems.iter().enumerate();
        all.filter(move |(_, found)| change.is_none_or(|id| found.changes.contains(&id)))
            .map(|(index, _)| index)
    }

    /// The usages of a change, or of all changes. A line that uses two of them counts once.
    pub fn usages_of(&self, change: Option<u32>) -> impl Iterator<Item = usize> {
        let mut seen = HashSet::new();
        let all = self.usages.iter().enumerate();
        all.filter(move |(_, usage)| change.is_none_or(|id| usage.change == id))
            .filter(move |(_, usage)| seen.insert((&usage.location.file, usage.location.line)))
            .map(|(index, _)| index)
    }

    pub fn tests_of(&self, change: Option<u32>) -> impl Iterator<Item = usize> {
        let mut seen = HashSet::new();
        let all = self.tests.iter().enumerate();
        all.filter(move |(_, test)| change.is_none() || test.change == change)
            .filter(move |(_, test)| seen.insert((&test.location.file, &test.name)))
            .map(|(index, _)| index)
    }

    pub fn tally(&self, change: Option<u32>) -> Tally {
        Tally {
            breaks: match change {
                Some(_) => self.problems_of(change).count(),
                None => self.breaks(),
            },
            usages: self.usages_of(change).count(),
        }
    }
}
