use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use knockon_protocol::Confirmation;

use super::compiler::Compiler;
use super::engine::NativeEngine;
use super::problems::is_code;
use crate::{Cancel, EngineError};

impl NativeEngine {
    pub(super) fn other_compiler(&self) -> Option<Compiler> {
        let configs = self.configs();
        let mut directories = configs.iter().filter_map(|config| config.parent());
        directories
            .find_map(|directory| Compiler::near(directory).filter(Compiler::is_another_engine))
    }

    /// Checks the projects that hold these files with each project's own compiler.
    pub(super) fn confirm_files(
        &self,
        files: &[PathBuf],
        cancel: &Cancel,
    ) -> Result<Confirmation, EngineError> {
        let mut by_config: BTreeMap<PathBuf, Vec<PathBuf>> = BTreeMap::new();
        for file in files.iter().filter(|file| is_code(file) && file.is_file()) {
            if let Some(config) = self.config_of(file) {
                by_config.entry(config).or_default().push(file.clone());
            }
        }
        let mut answer = Confirmation::default();
        for (config, files) in by_config {
            let compiler = config.parent().and_then(Compiler::near);
            let Some(compiler) = compiler.filter(Compiler::is_another_engine) else {
                continue;
            };
            match compiler.check(&config, cancel) {
                Ok(problems) => {
                    let wanted = problems
                        .into_iter()
                        .filter(|problem| files.contains(&problem.start.file));
                    answer.problems.extend(wanted);
                    answer.files.extend(files);
                }
                Err(EngineError::Reported(reason)) => answer.reason = Some(reason),
                Err(error) => return Err(error),
            }
            answer.typescript = compiler.version;
        }
        Ok(answer)
    }

    /// The nearest project that includes the file.
    fn config_of(&self, file: &Path) -> Option<PathBuf> {
        let mut configs: Vec<_> = self
            .configs()
            .into_iter()
            .filter(|config| {
                config
                    .parent()
                    .is_some_and(|folder| file.starts_with(folder))
            })
            .collect();
        configs.sort_by_key(|config| std::cmp::Reverse(config.components().count()));
        configs.into_iter().find(|config| {
            let files = self.files_of(config).unwrap_or_default();
            files.iter().any(|found| found == file)
        })
    }
}
