//! A copy has to look the same through the project's engine as through an engine of its own.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

use knockon_engine::{Cancel, CodeEngine, Declaration, Position, Role};
use knockon_git::{Copy, Repository};
use knockon_protocol::Location;

use crate::support::{Project, copied, engine_in};

const SERVICE: &str = "src/modules/users/services/users.ts";
const CONTROLLER: &str = "src/modules/users/controllers/users.ts";

struct Pair {
    project: Project,
    copy: Copy,
}

impl Pair {
    fn new(name: &str) -> Self {
        let project = Project::sample(name);
        let folder = project.root.with_extension("copy");
        if folder.exists() {
            fs::remove_dir_all(&folder).unwrap();
            project.git(&["worktree", "prune"]);
        }
        let copy = project.repository().copy_to(&folder).unwrap();
        Self { project, copy }
    }

    fn root(&self) -> &Path {
        self.copy.root()
    }

    fn write(&self, file: &str, text: &str) {
        let file = self.root().join(file);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, text).unwrap();
    }

    fn replace(&self, file: &str, old: &str, new: &str) {
        let text = fs::read_to_string(self.root().join(file)).unwrap();
        assert!(text.contains(old), "{file} doesn't hold {old}");
        self.write(file, &text.replacen(old, new, 1));
    }

    fn files(&self) -> Vec<PathBuf> {
        let mut folders = vec![self.root().join("src"), self.root().join("test")];
        let mut files = BTreeSet::new();
        while let Some(folder) = folders.pop() {
            for entry in fs::read_dir(folder).unwrap() {
                let path = entry.unwrap().path();
                match path.is_dir() {
                    true => folders.push(path),
                    false => drop(files.insert(path)),
                }
            }
        }
        files.into_iter().collect()
    }

    /// Compares every answer about every symbol, and gives what is different.
    fn differences(&self) -> Vec<String> {
        let other = Repository::new(self.root().to_owned());
        let view = copied(self.project.engine(), self.project.repository(), &other);
        let own = engine_in(self.root());
        let cancel = Cancel::default();
        let mut found = Vec::new();
        let mut compared = 0;
        for file in self.files() {
            let short = file.strip_prefix(self.root()).unwrap().display();
            let mut compare = |what: String, view: String, own: String| {
                compared += 1;
                if view != own {
                    found.push(format!("{short} {what}\n  view {view}\n  own  {own}"));
                }
            };
            let declared = own.declarations(&file, &cancel).unwrap();
            let seen = view.declarations(&file, &cancel).unwrap();
            compare("declarations".into(), names(&seen), names(&declared));
            let problems = |engine: &dyn CodeEngine| {
                let found = engine.problems(&file, &cancel).unwrap().into_iter();
                let mut found: Vec<_> = found
                    .map(|found| format!("{} {}", found.start.line, found.code))
                    .collect();
                found.sort();
                found.join(", ")
            };
            compare("problems".into(), problems(&view), problems(&own));
            for symbol in declared.iter().filter(|found| found.role == Role::Symbol) {
                let symbol = &symbol.symbol;
                let place = Position {
                    file: file.clone(),
                    line: symbol.line,
                    column: symbol.column,
                };
                let what = |question: &str| format!("{}:{} {question}", symbol.name, symbol.line);
                let both = |ask: &dyn Fn(&dyn CodeEngine) -> Vec<Location>| {
                    (self.places(ask(&view)), self.places(ask(&own)))
                };
                let (seen, known) = both(&|engine| engine.usages(&place, &cancel).unwrap());
                compare(what("usages"), seen, known);
                let (seen, known) = both(&|engine| engine.definition(&place, &cancel).unwrap());
                compare(what("definition"), seen, known);
                let (seen, known) =
                    both(&|engine| engine.implementations(&place, &cancel).unwrap());
                // Nobody can be asked about a symbol that only the copy has.
                let only_itself = self.places(vec![itself(&place)]);
                if !(known.is_empty() && seen == only_itself) {
                    compare(what("implementations"), seen, known);
                }
            }
        }
        // Without this, an empty project would look perfect.
        assert!(compared > 100, "compared only {compared} answers");
        found
    }

    fn places(&self, places: Vec<Location>) -> String {
        let places: BTreeSet<_> = places
            .into_iter()
            .map(|place| {
                let file = place.file.strip_prefix(self.root()).unwrap_or(&place.file);
                format!("{}:{}:{}", file.display(), place.line, place.column)
            })
            .collect();
        places.into_iter().collect::<Vec<_>>().join(" ")
    }

    fn assert_same(self) {
        let differences = self.differences();
        assert!(differences.is_empty(), "{}", differences.join("\n"));
        self.copy.delete().unwrap();
    }
}

fn itself(place: &Position) -> Location {
    Location {
        file: place.file.clone(),
        line: place.line,
        column: place.column,
    }
}

fn names(declarations: &[Declaration]) -> String {
    let names = declarations.iter().map(|found| {
        let symbol = &found.symbol;
        format!("{}:{}:{}", symbol.name, symbol.line, symbol.column)
    });
    names.collect::<Vec<_>>().join(" ")
}

#[test]
fn an_unchanged_copy_looks_like_the_project() {
    Pair::new("copy-same").assert_same();
}

#[test]
fn moved_lines_and_new_usages_are_followed() {
    let pair = Pair::new("copy-lines");
    let text = fs::read_to_string(pair.root().join(SERVICE)).unwrap();
    pair.write(SERVICE, &format!("// one\n// two\n{text}"));
    pair.write(
        "src/extra.ts",
        "import { UsersService } from './modules/users/services/users';\n\
         export class Extra {\n  constructor(private readonly users: UsersService) {}\n\
         \x20 first() {\n    return this.users.findOne('1');\n  }\n}\n",
    );
    pair.assert_same();
}

#[test]
fn a_renamed_method_is_another_symbol() {
    let pair = Pair::new("copy-renamed");
    pair.replace(SERVICE, "findOne(", "findById(");
    pair.assert_same();
}

#[test]
fn an_edited_signature_keeps_its_usages() {
    let pair = Pair::new("copy-signature");
    pair.replace(SERVICE, "findOne(", "findOne(extra: number, ");
    pair.assert_same();
}

#[test]
fn a_removed_file_leaves_errors_behind() {
    let pair = Pair::new("copy-removed");
    fs::remove_file(pair.root().join(CONTROLLER)).unwrap();
    pair.assert_same();
}

#[test]
fn edits_of_the_project_itself_stay_out_of_the_copy() {
    let pair = Pair::new("copy-both");
    let text = fs::read_to_string(pair.project.root.join(SERVICE)).unwrap();
    pair.project.write(SERVICE, &format!("// mine\n{text}"));
    pair.project
        .write("src/mine.ts", "export const mine = 1;\n");
    pair.replace(CONTROLLER, "findOne", "findSomeone");
    pair.assert_same();
}
