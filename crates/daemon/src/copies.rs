use std::path::Path;

use knockon_engine::{CodeEngine, Copied, Edited};
use knockon_git::{Difference, Repository};

use crate::error::AnswerError;

const READ_BY_TYPESCRIPT: [&str; 9] =
    ["ts", "tsx", "mts", "cts", "js", "jsx", "mjs", "cjs", "json"];

/// Lets the engine of a project answer about one of its copies.
pub fn copied<'a>(
    engine: &'a dyn CodeEngine,
    project: &Repository,
    copy: &Repository,
) -> Result<Copied<'a>, AnswerError> {
    if !project.is_related(copy)? {
        let reason = format!("{} is no copy of this project", copy.root().display());
        return Err(AnswerError::Refused(reason));
    }
    let edited = project.differences(copy, &is_read)?;
    if let Some(config) = edited.iter().find(|file| is_config(&file.path)) {
        return Err(AnswerError::NeedsOwnEngine(config.path.clone()));
    }
    let edited = edited.into_iter().map(edited_file).collect();
    Ok(Copied::new(engine, project.root(), copy.root(), edited))
}

fn is_read(file: &Path) -> bool {
    let ending = file.extension().and_then(|ending| ending.to_str());
    ending.is_some_and(|ending| READ_BY_TYPESCRIPT.contains(&ending))
}

/// The engine read these when it started.
fn is_config(file: &Path) -> bool {
    let name = file.file_name().and_then(|name| name.to_str());
    name.is_some_and(|name| {
        let is_ours = name.contains("tsconfig") || name.contains("jsconfig");
        is_ours && file.extension().is_some_and(|ending| ending == "json")
    })
}

fn edited_file(file: Difference) -> Edited {
    let replaced = file.replaced.into_iter();
    Edited {
        path: file.path,
        text: file.text,
        replaced: replaced.map(|lines| (lines.old, lines.new)).collect(),
    }
}
