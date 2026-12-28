use std::path::PathBuf;

use crate::repository::path;
use crate::{GitError, Repository};

impl Repository {
    /// Every file of the project, new ones included and ignored ones left out.
    pub fn files(&self) -> Result<Vec<PathBuf>, GitError> {
        let output = self.read(&mut self.git([
            "ls-files",
            "--cached",
            "--others",
            "--exclude-standard",
            "--deduplicate",
            "-z",
        ]))?;
        let names = output.split(|byte| *byte == 0);
        Ok(names.filter(|name| !name.is_empty()).map(path).collect())
    }
}
