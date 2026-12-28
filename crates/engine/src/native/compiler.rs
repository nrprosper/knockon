use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::thread;
use std::time::Duration;

use knockon_protocol::{Location, Problem};
use serde_json::Value;

use super::config::normalize;
use crate::{Cancel, EngineError};

const CHECK_EVERY: Duration = Duration::from_millis(20);

/// `Output file has not been built from source file`: a package this one needs isn't built.
const NOT_BUILT: u32 = 6305;

// Without these the compiler would write files into the project.
const WRITE_NOTHING: [&str; 9] = [
    "--noEmit",
    "--composite",
    "false",
    "--incremental",
    "false",
    "--tsBuildInfoFile",
    "null",
    "--emitDeclarationOnly",
    "false",
];

/// The TypeScript that a project installed for itself.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Compiler {
    pub version: String,
    script: PathBuf,
}

impl Compiler {
    /// Looks in `node_modules` from the directory upwards, as Node does.
    pub fn near(directory: &Path) -> Option<Self> {
        directory.ancestors().find_map(|directory| {
            let package = directory.join("node_modules/typescript");
            let text = std::fs::read_to_string(package.join("package.json")).ok()?;
            let details: Value = serde_json::from_str(&text).ok()?;
            Some(Self {
                version: details["version"].as_str()?.to_owned(),
                script: package.join("lib/tsc.js"),
            })
        })
    }

    /// Version 7 is the engine itself, so asking it again would confirm nothing.
    pub fn is_another_engine(&self) -> bool {
        let major = self.version.split('.').next();
        major.and_then(|major| major.parse().ok()) < Some(7)
    }

    pub fn check(&self, config: &Path, cancel: &Cancel) -> Result<Vec<Problem>, EngineError> {
        let directory = config.parent().unwrap_or(config);
        // A file, because a pipe would fill up while nobody reads it.
        let mut output = temporary_file()?;
        let mut process = Command::new("node")
            .arg(&self.script)
            .arg("--project")
            .arg(config)
            .args(["--pretty", "false"])
            .args(WRITE_NOTHING)
            .current_dir(directory)
            .stdin(Stdio::null())
            .stdout(output.try_clone()?)
            .stderr(Stdio::null())
            .spawn()
            .map_err(|error| EngineError::Reported(format!("can't run node: {error}")))?;
        loop {
            if cancel.is_cancelled() {
                let _ = process.kill();
                let _ = process.wait();
                return Err(EngineError::Cancelled);
            }
            if let Some(status) = process.try_wait()? {
                let mut text = String::new();
                output.seek(SeekFrom::Start(0))?;
                output.read_to_string(&mut text)?;
                let problems = parse(&text, directory)?;
                // It exits with 1 or 2 when it found problems, and otherwise something broke.
                if problems.is_empty() && !status.success() {
                    let reason = text.lines().next().unwrap_or("it stopped early");
                    return Err(EngineError::Reported(reason.to_owned()));
                }
                return Ok(problems);
            }
            thread::sleep(CHECK_EVERY);
        }
    }
}

fn temporary_file() -> io::Result<File> {
    use std::os::unix::fs::OpenOptionsExt;
    use std::sync::atomic::{AtomicU32, Ordering};
    static NEXT: AtomicU32 = AtomicU32::new(0);
    let number = NEXT.fetch_add(1, Ordering::Relaxed);
    let path = std::env::temp_dir().join(format!("knockon-check-{}-{number}", std::process::id()));
    let file = File::options()
        .read(true)
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&path)?;
    // Unlinked at once, so nothing stays behind even after a crash.
    std::fs::remove_file(path)?;
    Ok(file)
}

/// Reads lines such as `src/a.ts(3,7): error TS2322: Type …`, with indented lines for details.
fn parse(text: &str, directory: &Path) -> Result<Vec<Problem>, EngineError> {
    let mut problems: Vec<Problem> = Vec::new();
    for line in text.lines() {
        if line.starts_with(' ') {
            if let Some(problem) = problems.last_mut() {
                problem.message.push('\n');
                problem.message.push_str(line);
            }
            continue;
        }
        let Some((place, code, message)) = split(line) else {
            continue;
        };
        // A problem outside the code means that the code wasn't checked properly.
        let place = place.filter(|(file, ..)| !file.ends_with(".json") && code != NOT_BUILT);
        let Some((file, line, column)) = place else {
            return Err(EngineError::Reported(format!("TS{code}: {message}")));
        };
        problems.push(Problem {
            start: Location {
                file: normalize(&directory.join(file)),
                line,
                column,
            },
            end_line: line,
            end_column: column + 1,
            code,
            message: message.to_owned(),
        });
    }
    problems.sort_unstable();
    problems.dedup();
    Ok(problems)
}

type Place<'a> = (&'a str, u32, u32);

fn split(line: &str) -> Option<(Option<Place<'_>>, u32, &str)> {
    let (before, after) = line.split_once("error TS")?;
    let (code, message) = after.split_once(": ")?;
    let code = code.parse().ok()?;
    let place = before.strip_suffix("): ").and_then(|before| {
        let (file, numbers) = before.rsplit_once('(')?;
        let (line, column) = numbers.split_once(',')?;
        Some((file, line.parse().ok()?, column.parse().ok()?))
    });
    Some((place, code, message))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_places_codes_and_details() {
        let text = "../b (1).ts(2,14): error TS2322: Type 'a' is wrong.\n  Because of this.\nc.ts(1,2): error TS1005: ';' expected.\n";
        let found = parse(text, Path::new("/app/src")).unwrap();
        assert_eq!(found[0].start.file, Path::new("/app/b (1).ts"));
        assert_eq!((found[0].start.line, found[0].start.column), (2, 14));
        assert_eq!(found[0].message, "Type 'a' is wrong.\n  Because of this.");
        assert_eq!((found[1].code, found.len()), (1005, 2));
    }

    #[test]
    fn a_broken_config_confirms_nothing() {
        for text in [
            "error TS18003: No inputs were found.",
            "tsconfig.json(1,40): error TS6046: Argument for '--module'.",
            "a.ts(1,1): error TS6305: Output file has not been built.",
        ] {
            assert!(parse(text, Path::new("/app")).is_err());
        }
    }
}
