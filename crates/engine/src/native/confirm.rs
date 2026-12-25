use std::collections::{BTreeMap, HashMap, HashSet};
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
        let wanted: Vec<_> = files
            .iter()
            .filter(|file| file.is_file())
            .cloned()
            .collect();
        let mut answer = Confirmation::default();
        for (config, files) in self.by_config(&wanted) {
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

    /// Groups code files by the nearest project that includes them.
    pub(super) fn by_config(&self, files: &[PathBuf]) -> BTreeMap<PathBuf, Vec<PathBuf>> {
        let mut known: HashMap<PathBuf, HashSet<PathBuf>> = HashMap::new();
        let mut groups: BTreeMap<_, Vec<_>> = BTreeMap::new();
        for file in files.iter().filter(|file| is_code(file)) {
            if let Some(config) = self.config_of(file, &mut known) {
                groups.entry(config).or_default().push(file.clone());
            }
        }
        groups
    }

    fn config_of(
        &self,
        file: &Path,
        known: &mut HashMap<PathBuf, HashSet<PathBuf>>,
    ) -> Option<PathBuf> {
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
            let files = known.entry(config.clone()).or_insert_with(|| {
                let files = self.files_of(config).unwrap_or_default();
                files.into_iter().collect()
            });
            files.contains(file)
        })
    }
}
