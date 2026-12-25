use std::path::PathBuf;

use knockon_engine::{Cancel, CodeEngine, Version};
use knockon_git::{Edits, Repository};
use knockon_protocol::{ImpactPage, NewProblem};

use crate::analysis::Compared;
use crate::error::ImpactError;
use crate::nest::{self, Nests};
use crate::problems::Checker;

const BATCH: usize = 10;

/// Edits that nobody has written yet.
pub struct Planned {
    pub edits: Edits,
    /// The code as the edits would leave it.
    pub version: Version,
    /// The files that could break, the most likely first.
    pub files: Vec<PathBuf>,
    /// The old and the new name, which old errors can mention.
    pub renamed: Option<(String, String)>,
}

/// Finds out what planned edits would break. Lines count as they would be afterwards.
pub fn check_plan(
    engine: &dyn CodeEngine,
    repository: &Repository,
    plan: &Planned,
    cancel: &Cancel,
    respond: &dyn Fn(ImpactPage),
) -> Result<(), ImpactError> {
    let root = repository.root();
    let before = Version::default();
    let now = Some(&plan.version);
    let mut checker = Checker::new(engine, cancel, root, &plan.edits, &before, now);
    checker.renamed.clone_from(&plan.renamed);
    let total = u32::try_from(plan.files.len()).unwrap_or(u32::MAX);
    let mut page = ImpactPage {
        total,
        ..ImpactPage::default()
    };
    respond(page.clone());
    for batch in plan.files.chunks(BATCH) {
        let problems = checker.new_problems(batch)?.into_iter();
        let problems = problems.map(|problem| NewProblem {
            problem,
            changes: Vec::new(),
        });
        page.problems = problems.collect();
        page.done += u32::try_from(batch.len()).unwrap_or(u32::MAX);
        respond(page.clone());
    }
    page.problems.clear();
    let edited = nest::paths_of(root, &plan.edits);
    if nest::is_edited(&plan.edits) {
        let compared = Compared {
            engine,
            repository,
            before: &before,
            now,
            cancel,
        };
        let nest = Nests::read(&compared, &edited)?;
        page.missing = nest.missing();
        page.lost_routes = nest.lost_routes();
    }
    page.last = true;
    respond(page);
    Ok(())
}
