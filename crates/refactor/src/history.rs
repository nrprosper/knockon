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

    /// Writes a plan. It is remembered first, so nothing is ever written that can't be undone.
    pub fn apply(&self, plan: &Plan, root: &Path) -> Result<()> {
        let before = self.read()?;
        let mut done = before.clone();
        if !plan.is_undo {
            done.push(plan.clone());
            done.drain(..done.len().saturating_sub(KEPT));
            self.save(&done).map_err(|error| {
                let reason = format!("Undo can't be prepared: {error}. Nothing was changed");
                RefactorError::Refused(reason)
            })?;
        }
        let made = match write(plan, root) {
            Ok(made) => made,
            Err(error) => {
                let _ = self.save(&before);
                return Err(error);
            }
        };
        if plan.is_undo {
            done.pop();
        } else if let Some(moved) = done.last_mut().and_then(|plan| plan.moved.as_mut()) {
            moved.made = made;
        }
        // Should this fail, a later undo is refused or leaves an empty folder.
        let _ = self.save(&done);
        Ok(())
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
