//! Reads what a NestJS project is made of: modules, providers, routes and guards.
//!
//! It only reads the code and never runs it. What can't be known that way is marked, not guessed.

mod apps;
mod code;
mod decorators;
mod error;
mod modules;
mod names;
mod routes;
mod scope;
mod token;
mod value;
mod values;
mod wants;

use knockon_engine::{Cancel, CodeEngine, Version};
use knockon_git::Repository;
use knockon_protocol::{MissingProvider, NestModule, NestRoute};

use code::{Code, files_with_nest};
use scope::{Answer, Need};
use values::Values;

pub use error::NestError;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Nest {
    pub modules: Vec<NestModule>,
    pub routes: Vec<NestRoute>,
    needs: Vec<Need>,
}

impl Nest {
    /// What Nest can't create when the app starts. Only what is certain.
    pub fn missing(&self) -> Vec<MissingProvider> {
        let missing = self
            .needs
            .iter()
            .filter(|need| need.answer == Answer::Missing);
        missing.map(|need| need.wanted.clone()).collect()
    }

    /// What an older version still had, and this one doesn't.
    pub fn missing_since(&self, before: &Self) -> Vec<MissingProvider> {
        let had = |need: &Need, answer: fn(Answer) -> bool| {
            before.needs.iter().any(|old| {
                let (old_wanted, wanted) = (&old.wanted, &need.wanted);
                old_wanted.class == wanted.class
                    && old_wanted.needs == wanted.needs
                    && old_wanted.module == wanted.module
                    && answer(old.answer)
            })
        };
        let is_new = |need: &&Need| match need.answer {
            Answer::Missing => !had(need, |answer| answer == Answer::Missing),
            // A library that didn't have it before doesn't have it now.
            Answer::Library => had(need, |answer| answer == Answer::Found),
            Answer::Found | Answer::Unknown => false,
        };
        let missing = self.needs.iter().filter(is_new);
        missing.map(|need| need.wanted.clone()).collect()
    }
}

/// Reads one version of a project. A project without NestJS gives nothing.
pub fn read(
    engine: &dyn CodeEngine,
    repository: &Repository,
    version: &Version,
    cancel: &Cancel,
) -> Result<Nest, NestError> {
    let code = Code::new(engine, version, cancel);
    let files = files_with_nest(repository, version)?;
    code.load(&files)?;
    let values = Values::new(code);
    let apps = apps::read(&values, &files)?;
    let modules = modules::read(&values, &files, &apps)?;
    let wiring = scope::connect(&values, &modules, &apps)?;
    Ok(Nest {
        routes: routes::read(&values, &files, &modules, &apps)?,
        modules: modules::describe(&modules, &wiring.used_by),
        needs: wiring.needs,
    })
}
