use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};

use crate::error::{RefactorError, Result, refuse};
use crate::plan::Plan;
use crate::write::write;

const KEPT: usize = 10;

/// Writes plans, and remembers the last ones so that they can be undone, also tomorrow.
pub struct History {
    file: PathBuf,
}

impl History {
    /// The folder of `file` has to be private, because the file holds source code.
    pub fn new(file: PathBuf) -> Self {
        Self { file }
    }

    pub fn apply(&self, plan: &Plan, root: &Path) -> Result<()> {
        let mut done = self.read()?;
        let made = write(plan, root)?;
        if plan.is_undo {
            done.pop();
        } else {
            let mut plan = plan.clone();
            if let Some(moved) = &mut plan.moved {
                moved.made = made;
            }
            done.push(plan);
            done.drain(..done.len().saturating_sub(KEPT));
        }
        let saved = self.save(&done);
        saved.map_err(|error| {
            let reason = format!("The files were changed, but it can't be undone: {error}");
            RefactorError::Refused(reason)
        })
    }

    /// Plans to take back the last refactoring.
    pub fn undo(&self) -> Result<Plan> {
        match self.read()?.last() {
            Some(plan) => Ok(plan.reversed()),
            None => refuse("There is no refactoring to undo"),
        }
    }

    fn read(&self) -> Result<Vec<Plan>> {
        let text = match fs::read(&self.file) {
            Ok(text) => text,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(error) => return Err(error.into()),
        };
        // Another version may have written it differently, and then there is nothing to undo.
        Ok(serde_json::from_slice(&text).unwrap_or_default())
    }

    fn save(&self, plans: &[Plan]) -> io::Result<()> {
        let temporary = self.file.with_extension("new");
        let mut options = OpenOptions::new();
        options.write(true).create(true).truncate(true).mode(0o600);
        let mut output = options.open(&temporary)?;
        output.write_all(&serde_json::to_vec(plans)?)?;
        fs::rename(&temporary, &self.file)
    }
}
