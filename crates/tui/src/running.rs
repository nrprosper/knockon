//! What happens between choosing something to run and having it on screen.

use std::path::{Path, PathBuf};

use knockon_protocol::{IndexState, OutlineSymbol, Query};
use knockon_run::{Plan, Program, Test};

use crate::app::{App, Message, Page, Tab};
use crate::dialogs::Dialog;
use crate::effect::Effect;
use crate::event::ProgramEvent;
use crate::questions::Topic;
use crate::text::{count, short_name};
use crate::work::Look;

/// Calls that declare a test or a group of them.
const TESTS: [&str; 6] = ["describe", "it", "test", "suite", "context", "specify"];

impl App {
    pub fn is_showing_run(&self) -> bool {
        match self.pages.last() {
            Some(page) => matches!(page, Page::Run),
            None => self.tab == Tab::Run,
        }
    }

    pub fn is_in_program(&self) -> bool {
        let is_covered = self.dialog.is_some() || self.finder.is_some();
        !is_covered && self.is_showing_run() && self.run.is_in_program()
    }

    /// Starts programs, once the user has said that this project's code may run.
    pub fn run_programs(&mut self, programs: Vec<Program>) -> Vec<Effect> {
        let is_harmless = programs.iter().all(|program| program.is_shell);
        if !is_harmless && self.is_trusted != Some(true) {
            self.dialog = Some(Dialog::Run(programs));
            return Vec::new();
        }
        if !self.is_showing_run() {
            // Escape goes back to the code or the impact that it was started from.
            self.pages.push(Page::Run);
        }
        let now = self.time();
        let starts = programs
            .into_iter()
            .map(|program| self.run.start(program, now));
        starts.collect::<Vec<_>>().concat()
    }

    pub fn trust_and_run(&mut self, programs: Vec<Program>) -> Vec<Effect> {
        self.is_trusted = Some(true);
        let is_allowed = true;
        let mut effects = vec![Effect::Ask(Topic::Allowed, Query::SetTrust { is_allowed })];
        effects.extend(self.run_programs(programs));
        effects
    }

    pub fn hear_program(&mut self, id: u64, event: ProgramEvent) -> Vec<Effect> {
        match event {
            ProgramEvent::Started(terminal) => self.run.show_started(id, terminal),
            ProgramEvent::Printed => self.run.show_printed(id),
            ProgramEvent::Ended(exit) => {
                let now = self.time();
                let (effects, news) = self.run.show_ended(id, exit, now);
                if let Some(news) = news.filter(|_| !self.is_showing_run()) {
                    self.message = Some(match news {
                        Ok(text) => Message::Done(text),
                        Err(text) => Message::Problem(text),
                    });
                }
                return effects;
            }
        }
        Vec::new()
    }

    /// Quits, but not before asking when something still runs.
    pub fn quit(&mut self) {
        let running = self.run.titles_of_running();
        if running.is_empty() {
            self.should_quit = true;
        } else {
            self.dialog = Some(Dialog::Quit(running));
        }
    }

    /// Runs the test at a line, or the whole file when no line is given.
    pub fn test_file(&mut self, file: PathBuf, line: Option<u32>) -> Vec<Effect> {
        if !is_test(&file) {
            let name = short_name(&self.root, &file);
            let text =
                format!("{name} holds no tests. Press 5 for the tests that your edits reach");
            self.message = Some(Message::Problem(text));
            return Vec::new();
        }
        let is_ready = matches!(self.index, IndexState::Ready { .. });
        match line.filter(|_| is_ready) {
            Some(line) => {
                self.wanted_test = Some((file.clone(), line));
                vec![Effect::Ask(Topic::Tests, Query::Outline { file })]
            }
            None => vec![Effect::Look(Look::Tests(vec![Test { file, name: None }]))],
        }
    }

    pub fn show_tests_of_file(&mut self, symbols: &[OutlineSymbol]) -> Vec<Effect> {
        let Some((file, line)) = self.wanted_test.take() else {
            return Vec::new();
        };
        let name = test_at(symbols, line);
        vec![Effect::Look(Look::Tests(vec![Test { file, name }]))]
    }

    pub fn show_test_plan(&mut self, plan: Plan) -> Vec<Effect> {
        if let [first, rest @ ..] = plan.unknown.as_slice() {
            let more = match rest.len() {
                0 => String::new(),
                rest => format!(" and {} more", count(rest, "file")),
            };
            let name = short_name(&self.root, first);
            let text = format!("No script in a package.json runs {name}{more}");
            self.message = Some(Message::Problem(text));
        }
        if plan.programs.is_empty() {
            return Vec::new();
        }
        self.run_programs(plan.programs)
    }
}

fn is_test(file: &Path) -> bool {
    let name = file.file_name().unwrap_or_default().to_string_lossy();
    let is_named_so = [".spec.", ".test.", "-spec.", "-test.", ".e2e."];
    is_named_so.iter().any(|part| name.contains(part))
        || file.iter().any(|folder| folder == "__tests__")
}

/// The descriptions of the last test that starts at or before a line, joined with ` › `.
fn test_at(symbols: &[OutlineSymbol], line: u32) -> Option<String> {
    let before = symbols.iter().take_while(|symbol| symbol.line <= line);
    let before: Vec<_> = before.collect();
    let is_test = |symbol: &&&OutlineSymbol| {
        let call = symbol.name.split(['(', '.', ' ']).next();
        call.is_some_and(|call| TESTS.contains(&call))
    };
    let last = before.iter().rev().find(is_test)?;
    let mut names = vec![description(&last.name)];
    let mut depth = last.depth;
    let above = before.iter().rev().filter(|symbol| symbol.line < last.line);
    for symbol in above {
        if symbol.depth < depth {
            depth = symbol.depth;
            names.push(description(&symbol.name));
        }
    }
    names.reverse();
    Some(names.join(" › "))
}

// `it('works', …)` becomes `works`.
fn description(call: &str) -> &str {
    let quoted = call.find(['\'', '"', '`']).and_then(|start| {
        let quote = &call[start..=start];
        call.get(start + 1..call.rfind(quote)?)
    });
    quoted.filter(|text| !text.is_empty()).unwrap_or(call)
}

#[cfg(test)]
mod tests {
    use knockon_protocol::SymbolKind;

    use super::*;

    fn symbol((name, line, depth): (&str, u32, u32)) -> OutlineSymbol {
        OutlineSymbol {
            name: name.to_owned(),
            kind: SymbolKind::Function,
            line,
            column: 1,
            depth,
        }
    }

    #[test]
    fn finds_the_test_under_the_cursor() {
        let symbols = [
            ("price", 1, 0),
            ("describe('Users')", 3, 0),
            ("beforeEach()", 4, 1),
            ("it('finds one')", 7, 1),
            ("describe('admins')", 12, 1),
            ("it.only(\"it's allowed\")", 13, 2),
            ("found", 14, 3),
        ]
        .map(symbol);
        for (line, wanted) in [
            (1, None),
            (3, Some("Users")),
            (5, Some("Users")),
            (9, Some("Users › finds one")),
            (12, Some("Users › admins")),
            (15, Some("Users › admins › it's allowed")),
        ] {
            assert_eq!(test_at(&symbols, line).as_deref(), wanted, "line {line}");
        }
    }

    #[test]
    fn knows_test_files_by_their_name() {
        for file in ["a/users.spec.ts", "app.e2e-spec.ts", "__tests__/users.ts"] {
            assert!(is_test(Path::new(file)), "{file}");
        }
        assert!(!is_test(Path::new("src/spec/users.ts")));
    }
}
