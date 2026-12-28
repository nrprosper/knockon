use crate::repository::text;
use crate::{GitError, Repository};

impl Repository {
    /// Commits what is staged, running the project's hooks. Returns the new short hash.
    pub fn commit(&self, message: &str) -> Result<String, GitError> {
        let mut command = self.interactive();
        command
            .args(["commit", "--quiet", "--file=-"])
            .env("GIT_TERMINAL_PROMPT", "0");
        self.write(&mut command, message.as_bytes())?;
        let hash = self.read(&mut self.git(["rev-parse", "--short", "HEAD"]))?;
        Ok(text(&hash).trim().to_owned())
    }
}
