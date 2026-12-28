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
        let mut groups: BTreeMap<_, Vec<_>> = BTreeMap::new();
        for file in files.iter().filter(|file| is_code(file)) {
            if let Some(config) = self.config_of(file) {
                groups.entry(config).or_default().push(file.clone());
            }
        }
        groups
    }

    fn config_of(&self, file: &Path) -> Option<PathBuf> {
        let mut configs = self.configs_above(file).into_iter();
        configs.find(|config| self.members_of(config).contains(file))
    }

    /// The project that a file without a project would join: the one of its closest neighbours.
    pub(super) fn config_around(&self, file: &Path) -> Option<PathBuf> {
        let configs = self.configs_above(file);
        let holds = |config: &PathBuf, folder: &Path| {
            let members = self.members_of(config);
            members.iter().any(|member| member.starts_with(folder))
        };
        let mut folders = file.ancestors().skip(1);
        folders.find_map(|folder| {
            let mut configs = configs.iter();
            configs.find(|config| holds(config, folder)).cloned()
        })
    }

    /// The projects in the folders above a file, the closest first.
    fn configs_above(&self, file: &Path) -> Vec<PathBuf> {
        let is_above = |config: &PathBuf| {
            let folder = config.parent();
            folder.is_some_and(|folder| file.starts_with(folder))
        };
        let mut configs: Vec<_> = self.configs().into_iter().filter(is_above).collect();
        configs.sort_by_key(|config| std::cmp::Reverse(config.components().count()));
        configs
    }
}
