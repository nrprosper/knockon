//! Reads what a NestJS project is made of: modules, providers, routes and guards.
//!
//! It only reads the code and never runs it. What can't be known that way is marked, not guessed.

mod apps;
mod code;
mod compare;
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

use std::collections::HashSet;
use std::path::PathBuf;

use knockon_engine::{Cancel, CodeEngine, Version};
use knockon_git::Repository;
use knockon_protocol::{NestModule, NestRoute};

use code::{Code, files_with_nest};
use scope::Need;
use values::Values;

pub use code::has_nest;
pub use error::NestError;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Nest {
    pub modules: Vec<NestModule>,
    pub routes: Vec<NestRoute>,
    /// Every file that this depends on.
    pub files: HashSet<PathBuf>,
    needs: Vec<Need>,
    /// Whether an app imports something that can't be read.
    is_partial: bool,
}

/// Reads one version of a project. A project without NestJS gives nothing.
pub fn read(
    engine: &dyn CodeEngine,
    repository: &Repository,
    version: &Version,
    cancel: &Cancel,
) -> Result<Nest, NestError> {
    let files = files_with_nest(repository, version)?;
    if files.is_empty() {
        return Ok(Nest::default());
    }
    let code = Code::new(engine, version, cancel);
    code.load(&files)?;
    let values = Values::new(code);
    let apps = apps::read(&values, &files)?;
    let modules = modules::read(&values, &files, &apps)?;
    let wiring = scope::connect(&values, &modules, &apps)?;
    Ok(Nest {
        routes: routes::read(&values, &files, &modules, &apps)?,
        modules: modules::describe(&modules, &wiring.used_by),
        needs: wiring.needs,
        is_partial: wiring.is_partial,
        files: values.code.into_files(),
    })
}
