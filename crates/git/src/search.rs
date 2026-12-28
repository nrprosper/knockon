use std::path::PathBuf;

use crate::repository::path;
use crate::{GitError, Repository};

impl Repository {
    /// Files on disk that hold any of these words, new files included and ignored ones left out.
    pub fn files_with_words(&self, words: &[String]) -> Result<Vec<PathBuf>, GitError> {
        self.grep(words, &["--word-regexp"])
    }

    /// The same for texts that can start or end inside a word.
    pub fn files_with_texts(&self, texts: &[String]) -> Result<Vec<PathBuf>, GitError> {
        self.grep(texts, &[])
    }

    fn grep(&self, texts: &[String], options: &[&str]) -> Result<Vec<PathBuf>, GitError> {
        if texts.is_empty() {
            return Ok(Vec::new());
        }
        let mut command = self.git(["grep", "--untracked", "--files-with-matches", "-z", "-I"]);
        command.arg("--fixed-strings").args(options);
        for text in texts {
            command.arg("-e").arg(text);
        }
        let output = self.read(&mut command)?;
        let names = output.split(|byte| *byte == 0);
        Ok(names.filter(|name| !name.is_empty()).map(path).collect())
    }
}
