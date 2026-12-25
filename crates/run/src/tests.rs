//! Turns tests into commands, in the way that the project itself runs them.

use std::ffi::OsString;
use std::path::{Path, PathBuf};

use crate::Program;
use crate::packages::{Manifest, Script};
use crate::shell::{Word, last_command, quoted};

/// A test file, and one test in it when only that one should run.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Test {
    pub file: PathBuf,
    /// All descriptions around it, joined with ` › `.
    pub name: Option<String>,
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Plan {
    pub programs: Vec<Program>,
    /// Test files that nothing in the project seems to run.
    pub unknown: Vec<PathBuf>,
}

/// One command for each package and way of running tests.
pub fn plan_tests(root: &Path, tests: &[Test]) -> Plan {
    let mut plan = Plan::default();
    let mut groups: Vec<(Runner, Vec<&Test>)> = Vec::new();
    for test in tests {
        let Some(runner) = Runner::of(root, &test.file) else {
            if !plan.unknown.contains(&test.file) {
                plan.unknown.push(test.file.clone());
            }
            continue;
        };
        match groups.iter_mut().find(|(known, _)| *known == runner) {
            Some((_, tests)) => tests.push(test),
            None => groups.push((runner, vec![test])),
        }
    }
    let programs = groups.iter().map(|(runner, tests)| runner.program(tests));
    plan.programs = programs.collect();
    plan
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Jest,
    Vitest,
    Mocha,
    Node,
}

#[derive(Debug, PartialEq, Eq)]
struct Runner {
    kind: Kind,
    /// The script, without the files that it names itself.
    line: String,
    folder: PathBuf,
    search: Vec<PathBuf>,
}

impl Runner {
    fn of(root: &Path, file: &Path) -> Option<Self> {
        let folders = || {
            let folders = file.ancestors().skip(1);
            folders.take_while(|folder| folder.starts_with(root))
        };
        let (folder, kind, line) = folders().find_map(|folder| {
            let (kind, line) = runner_in(&Manifest::read(folder)?, file)?;
            Some((folder, kind, line))
        })?;
        let programs = folders().filter(|above| folder.starts_with(above));
        let programs = programs.map(|folder| folder.join("node_modules/.bin"));
        Some(Self {
            kind,
            line,
            folder: folder.to_owned(),
            search: programs.filter(|folder| folder.is_dir()).collect(),
        })
    }

    fn program(&self, tests: &[&Test]) -> Program {
        let mut files: Vec<&Path> = Vec::new();
        for test in tests {
            let file = test.file.strip_prefix(&self.folder).unwrap_or(&test.file);
            if !files.contains(&file) {
                files.push(file);
            }
        }
        // Several names would also run tests of the same name in other files.
        let name = match tests {
            [test] => test.name.as_deref().and_then(pattern),
            _ => None,
        };
        let mut arguments: Vec<OsString> = Vec::new();
        if let Some(name) = name {
            let option = match self.kind {
                Kind::Jest | Kind::Vitest => "-t",
                Kind::Mocha => "--grep",
                Kind::Node => "--test-name-pattern",
            };
            arguments.extend([option.into(), name.into()]);
        }
        if self.kind == Kind::Jest {
            arguments.push("--runTestsByPath".into());
        }
        arguments.extend(files.iter().map(|file| file.as_os_str().to_owned()));

        let words = arguments.iter().map(|word| quoted(&word.to_string_lossy()));
        let shown = [self.line.clone()].into_iter().chain(words);
        let script = format!("{} \"$@\"", self.line);
        let words = ["sh".into(), "-c".into(), script.into(), "test".into()];
        Program {
            title: title(&files, tests),
            shown: shown.collect::<Vec<_>>().join(" "),
            words: words.into_iter().chain(arguments).collect(),
            folder: self.folder.clone(),
            search: self.search.clone(),
            is_shell: false,
        }
    }
}

fn title(files: &[&Path], tests: &[&Test]) -> String {
    if let [
        Test {
            name: Some(name), ..
        },
    ] = tests
    {
        return name.clone();
    }
    match files {
        [file] => {
            let name = file.file_name().unwrap_or(file.as_os_str());
            name.to_string_lossy().into_owned()
        }
        _ => format!("{} test files", files.len()),
    }
}

/// A pattern that fits one test, or nothing when its name is only known while it runs.
fn pattern(name: &str) -> Option<String> {
    let calls = ["describe(", "describe.", "it(", "it.", "test(", "test."];
    let is_made_later = |part: &str| {
        let is_call = calls.iter().any(|call| part.starts_with(call));
        is_call || part.contains(['$', '%', '\\', '`']) || part.contains("...")
    };
    let parts: Vec<_> = name.split(" › ").collect();
    if parts.iter().any(|part| is_made_later(part)) {
        return None;
    }
    let mut pattern = String::new();
    for letter in parts.join(" ").chars() {
        if "^$\\.*+?()[]{}|/".contains(letter) {
            pattern.push('\\');
        }
        pattern.push(letter);
    }
    pattern.push('$');
    Some(pattern)
}

/// The script that fits a file best, or the runner that the package depends on.
fn runner_in(manifest: &Manifest, file: &Path) -> Option<(Kind, String)> {
    let is_e2e = is_end_to_end(&file.to_string_lossy());
    let found = manifest.scripts.0.iter().filter_map(|script| {
        let (kind, line) = runner_of(script)?;
        Some((rank(&script.name, is_e2e), kind, line))
    });
    // The first of the best, because `min_by_key` keeps the order.
    if let Some((_, kind, line)) = found.min_by_key(|(rank, ..)| *rank) {
        return Some((kind, line));
    }
    let known = [
        (Kind::Vitest, "vitest", "vitest --run"),
        (Kind::Jest, "jest", "jest"),
        (Kind::Mocha, "mocha", "mocha"),
    ];
    let mut known = known.into_iter();
    let (kind, _, line) = known.find(|(_, package, _)| manifest.uses(package))?;
    Some((kind, line.to_owned()))
}

fn is_end_to_end(text: &str) -> bool {
    text.contains("e2e")
}

fn rank(name: &str, is_e2e: bool) -> u8 {
    let has_other_use = ["watch", "debug", "cov", "ci", "update"];
    let words: Vec<_> = name.split([':', '-', '_', '.']).collect();
    let mut rank = u8::from(is_end_to_end(name) != is_e2e) * 4;
    rank += u8::from(words.iter().any(|word| has_other_use.contains(word))) * 2;
    rank + u8::from(name != "test" && !is_e2e)
}

// These are followed by a file, and not by a value of their own.
const SWITCHES: [&str; 12] = [
    "--bail",
    "--ci",
    "--detectOpenHandles",
    "--exit",
    "--forceExit",
    "--passWithNoTests",
    "--recursive",
    "--run",
    "--runInBand",
    "--silent",
    "--typecheck",
    "--verbose",
];

// Watching never ends, and a part of the tests never covers enough.
const UNWANTED: [&str; 6] = [
    "--coverage",
    "--inspect-brk",
    "--runTestsByPath",
    "--watch",
    "--watchAll",
    "-w",
];

fn runner_of(script: &Script) -> Option<(Kind, String)> {
    let (before, words) = last_command(&script.command);
    let (kind, at) = words.iter().enumerate().find_map(|(index, word)| {
        let name = Path::new(&word.text).file_name()?.to_str()?;
        let kind = match name {
            "jest" | "jest.js" => Kind::Jest,
            "vitest" | "vitest.mjs" => Kind::Vitest,
            "mocha" | "_mocha" | "mocha.js" => Kind::Mocha,
            "node" if words.iter().any(|word| word.text == "--test") => Kind::Node,
            _ => return None,
        };
        Some((kind, index))
    })?;
    let first = words.iter().find(|word| !word.text.contains('='))?;
    if first.text == "echo" {
        return None;
    }
    let (start, options) = words.split_at(at + 1);
    let mut kept: Vec<&str> = start.iter().map(|word| word.raw.as_str()).collect();
    let mut previous: Option<&Word> = None;
    for word in options {
        let is_option = word.text.starts_with('-');
        let is_unwanted = UNWANTED.contains(&word.text.as_str());
        if is_unwanted {
            continue;
        }
        if is_option || is_value(word, previous) {
            kept.push(&word.raw);
        }
        previous = Some(word);
    }
    if kind == Kind::Vitest {
        kept.insert(at + 1, "--run");
    }
    let line = kept.join(" ");
    let line = match before {
        "" => line,
        before => format!("{before} {line}"),
    };
    Some((kind, line))
}

/// Whether a word belongs to the option before it. Otherwise it says which tests to run.
fn is_value(word: &Word, previous: Option<&Word>) -> bool {
    let is_tests = ["*", "{", ".spec.", ".test."];
    let Some(previous) = previous else {
        return false;
    };
    previous.text.starts_with('-')
        && !previous.text.contains('=')
        && previous.text != "--test"
        && !SWITCHES.contains(&previous.text.as_str())
        && !is_tests.iter().any(|part| word.text.contains(part))
}
