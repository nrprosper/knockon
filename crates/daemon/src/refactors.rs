use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use knockon_engine::{Cancel, CodeEngine};
use knockon_git::Repository;
use knockon_impact::{Planned, check_plan};
use knockon_protocol::{Applied, Query, Response};
use knockon_refactor::{History, Plan, Project, RefactorError};
use knockon_refactor::{change_signature, move_file, rename, signature};

use crate::answers::{at, count};
use crate::error::AnswerError;
use crate::lifecycle::create_private_directory;

/// Older previews are forgotten, and have to be made again.
const KEPT: usize = 8;

/// The plans that clients can still confirm. Only this writes to the project's files.
pub struct Refactors {
    history_file: PathBuf,
    plans: Mutex<Plans>,
}

#[derive(Default)]
struct Plans {
    last_id: u64,
    waiting: VecDeque<(u64, Arc<Plan>)>,
}

impl Refactors {
    pub fn new(history_file: PathBuf) -> Self {
        Self {
            history_file,
            plans: Mutex::default(),
        }
    }

    /// Answers with the plan first, and then with what it would break.
    pub fn plan(
        &self,
        engine: &dyn CodeEngine,
        repository: &Repository,
        query: Query,
        cancel: &Cancel,
        respond: &impl Fn(Response),
    ) -> Result<(), AnswerError> {
        let project = Project {
            engine,
            repository,
            cancel,
        };
        let plan = match query {
            Query::Rename {
                file,
                line,
                column,
                name,
            } => rename(project, &at(file, line, column), &name)?,
            Query::Move { from, to } => move_file(project, &from, &to)?,
            Query::ChangeSignature {
                file,
                line,
                column,
                parameters,
            } => change_signature(project, &at(file, line, column), &parameters)?,
            Query::Signature { file, line, column } => {
                let found = signature(project, &at(file, line, column))?;
                respond(Response::Signature(found));
                return Ok(());
            }
            _ => self.history()?.undo()?,
        };
        let root = repository.root();
        let plan = Arc::new(plan);
        respond(Response::Plan(knockon_protocol::Plan {
            id: self.keep(&plan),
            title: plan.title.clone(),
            patch: plan.patch(root),
            files: count(plan.file_count()),
            notes: plan.notes.clone(),
        }));
        let planned = Planned {
            edits: plan.edits(root),
            version: plan.version(),
            files: plan.to_check(),
            renamed: plan.renamed.clone(),
        };
        check_plan(engine, repository, &planned, cancel, &|page| {
            respond(Response::Impact(Box::new(page)));
        })?;
        Ok(())
    }

    pub fn apply(
        &self,
        engine: &dyn CodeEngine,
        repository: &Repository,
        id: u64,
    ) -> Result<Applied, AnswerError> {
        // Held until everything is written, so two plans never mix.
        let mut plans = self.lock();
        let found = plans.waiting.iter().position(|(known, _)| *known == id);
        let Some((_, plan)) = found.and_then(|index| plans.waiting.remove(index)) else {
            let reason = "This preview is too old. Start again".to_owned();
            return Err(AnswerError::Refused(reason));
        };
        self.history()?.apply(&plan, repository.root())?;
        // It is written now, whatever the engine says. A broken engine starts again and reads it.
        let _ = engine.files_changed(&plan.changed_files());
        let moved = plan.moved.as_ref();
        Ok(Applied {
            title: plan.title.clone(),
            files: count(plan.file_count()),
            moved: moved.map(|moved| (moved.from.clone(), moved.to.clone())),
        })
    }

    /// Waits for a plan that is being written.
    pub fn finish(&self) {
        drop(self.lock());
    }

    fn history(&self) -> Result<History, RefactorError> {
        if let Some(directory) = self.history_file.parent() {
            create_private_directory(directory)?;
        }
        Ok(History::new(self.history_file.clone()))
    }

    fn keep(&self, plan: &Arc<Plan>) -> u64 {
        let mut plans = self.lock();
        plans.last_id += 1;
        let id = plans.last_id;
        plans.waiting.push_back((id, Arc::clone(plan)));
        if plans.waiting.len() > KEPT {
            plans.waiting.pop_front();
        }
        id
    }

    fn lock(&self) -> MutexGuard<'_, Plans> {
        self.plans.lock().unwrap_or_else(PoisonError::into_inner)
    }
}
