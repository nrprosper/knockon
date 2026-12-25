use std::fs;
use std::path::{Path, PathBuf};

use knockon_protocol::{
    Applied, ClientMessage, Confirmation, ErrorKind, Failure, ImpactPage, ImpactScope, Location,
    NestPage, OutlineSymbol, Plan, PlanNote, Problem, ProblemsPage, Query, Response, ServerMessage,
    Signature, Symbol, SymbolKind, UsagesPage,
};

type Texts = Vec<(PathBuf, String, String)>;

/// Answers like the real daemon, but finds names by comparing words.
#[derive(Default)]
pub struct Daemon {
    pub problems: Vec<Problem>,
    /// Errors that exist but aren't in a changed file.
    pub other_problems: Vec<Problem>,
    pub confirmed: Vec<Problem>,
    pub confirm_failure: Option<String>,
    pub is_allowed: Option<bool>,
    pub impact: Vec<ImpactPage>,
    pub staged_impact: Vec<ImpactPage>,
    pub nest: Vec<NestPage>,
    pub asked: Vec<Query>,
    pub notes: Vec<PlanNote>,
    /// What a refactoring breaks.
    pub broken: Vec<ImpactPage>,
    /// Why the next plan can't be written.
    pub write_failure: Option<String>,
    /// The files of each plan, as they were and as they would be.
    plans: Vec<Texts>,
    written: Vec<Texts>,
    moved: Option<(PathBuf, PathBuf)>,
    undoes: Option<u64>,
}

impl Daemon {
    pub fn answer(&mut self, root: &Path, message: ClientMessage) -> Vec<ServerMessage> {
        let ClientMessage::Request { id, query } = message else {
            return Vec::new();
        };
        self.asked.push(query.clone());
        let responses = self.responses(root, query);
        let wrap = |response| ServerMessage::Response { id, response };
        responses.into_iter().map(wrap).collect()
    }

    fn responses(&mut self, root: &Path, query: Query) -> Vec<Response> {
        let one = |response| vec![response];
        let page = |problems, checked, total| {
            Response::Problems(ProblemsPage {
                problems,
                checked,
                total,
                last: checked == total,
            })
        };
        match query {
            Query::Sync => vec![Response::Synced],
            Query::Usages { file, line, column } => {
                let locations = uses(root, &word_at(&file, line, column));
                let total = u32::try_from(locations.len()).unwrap();
                let last = true;
                one(Response::Usages(UsagesPage {
                    locations,
                    total,
                    last,
                }))
            }
            Query::Definition { file, line, column } => {
                let mut locations = uses(root, &word_at(&file, line, column));
                locations.retain(|place| text_of(place).ends_with('{'));
                one(Response::Places { locations })
            }
            Query::Implementations { .. } => one(Response::Places {
                locations: Vec::new(),
            }),
            Query::Describe { file, line, column } => {
                let word = word_at(&file, line, column);
                let text = Some(format!(
                    "(method) {word}(id: number): User\n\nFinds a user."
                ));
                one(Response::Description { text })
            }
            Query::Symbols { text } => {
                let locations = uses(root, &text).into_iter();
                let symbols = locations.filter(|place| text_of(place).ends_with('{'));
                let symbols = symbols.map(|location| Symbol {
                    name: text.clone(),
                    kind: SymbolKind::Method,
                    container: Some("Users".to_owned()),
                    location,
                });
                one(Response::Symbols {
                    symbols: symbols.collect(),
                    is_partial: false,
                })
            }
            Query::Outline { file } => {
                let names = if file.ends_with("users.spec.ts") {
                    [
                        ("describe('Users')", SymbolKind::Function, 1, 0),
                        ("it('finds one')", SymbolKind::Function, 2, 1),
                    ]
                } else {
                    [
                        ("Users", SymbolKind::Class, 1, 0),
                        ("find", SymbolKind::Method, 2, 1),
                    ]
                };
                let symbols = names.map(|(name, kind, line, depth)| OutlineSymbol {
                    name: name.to_owned(),
                    kind,
                    line,
                    column: 3,
                    depth,
                });
                one(Response::Outline {
                    symbols: symbols.to_vec(),
                })
            }
            Query::Problems { files } => {
                let mut problems = self.problems.clone();
                problems.retain(|problem| files.contains(&problem.start.file));
                one(page(problems, 1, 1))
            }
            Query::AllProblems => vec![
                page(self.problems.clone(), 1, 2),
                page(self.other_problems.clone(), 2, 2),
            ],
            Query::Confirm { .. } if self.confirm_failure.is_some() => {
                one(Response::Failed(Failure {
                    error: ErrorKind::Engine,
                    message: self.confirm_failure.clone().unwrap(),
                }))
            }
            Query::Confirm { files } => one(Response::Confirmed(Confirmation {
                typescript: "5.9.3".to_owned(),
                files,
                problems: self.confirmed.clone(),
                reason: None,
            })),
            Query::Trust => one(self.trust()),
            Query::SetTrust { is_allowed } => {
                self.is_allowed = Some(is_allowed);
                one(self.trust())
            }
            Query::Impact { scope } => {
                let pages = match scope {
                    ImpactScope::Staged => &self.staged_impact,
                    ImpactScope::Uncommitted | ImpactScope::Branch => &self.impact,
                };
                let pages = pages.iter().cloned().map(Box::new);
                pages.map(Response::Impact).collect()
            }
            Query::Nest => self.nest.iter().cloned().map(Response::Nest).collect(),
            Query::Rename {
                file,
                line,
                column,
                name,
            } => {
                let old = word_at(&file, line, column);
                let mut texts: Texts = Vec::new();
                for place in uses(root, &old).into_iter().rev() {
                    if texts.last().is_none_or(|(file, ..)| *file != place.file) {
                        let text = fs::read_to_string(&place.file).unwrap();
                        texts.push((place.file.clone(), text.clone(), text));
                    }
                    let text = &mut texts.last_mut().unwrap().2;
                    let lines = text.split_inclusive('\n').take(place.line as usize - 1);
                    let start = lines.map(str::len).sum::<usize>() + place.column as usize - 1;
                    text.replace_range(start..start + old.len(), &name);
                }
                texts.reverse();
                self.plan(root, format!("Rename {old} to {name}"), texts)
            }
            Query::Move { from, to } => {
                let short = |file: &Path| file.strip_prefix(root).unwrap().display().to_string();
                let title = format!("Move {} to {}", short(&from), short(&to));
                self.moved = Some((from, to));
                self.plan(root, title, Vec::new())
            }
            Query::Signature { file, line, column } => {
                one(Response::Signature(self.signature(file, line, column)))
            }
            Query::ChangeSignature { .. } => self.plan(root, "Change it".to_owned(), Vec::new()),
            Query::Undo => match self.written.pop() {
                Some(texts) => {
                    self.undoes = Some(self.plans.len() as u64);
                    let back = texts.into_iter().map(|(file, old, new)| (file, new, old));
                    self.plan(root, "Undo it".to_owned(), back.collect())
                }
                None => one(refused("There is no refactoring to undo")),
            },
            Query::Apply { plan } => {
                if let Some(reason) = self.write_failure.take() {
                    return one(refused(&reason));
                }
                let texts = self.plans[usize::try_from(plan).unwrap()].clone();
                for (file, _, new) in &texts {
                    fs::write(file, new).unwrap();
                }
                let files = u32::try_from(texts.len()).unwrap();
                // Undoing isn't something to undo.
                if self.undoes.take() != Some(plan) {
                    self.written.push(texts);
                }
                let moved = self.moved.take();
                if let Some((from, to)) = &moved {
                    fs::create_dir_all(to.parent().unwrap()).unwrap();
                    fs::rename(from, to).unwrap();
                }
                one(Response::Applied(Applied {
                    title: "Done".to_owned(),
                    files,
                    moved,
                }))
            }
            Query::Status | Query::InCopy { .. } | Query::Unknown => Vec::new(),
        }
    }

    fn plan(&mut self, root: &Path, title: String, texts: Texts) -> Vec<Response> {
        let plan = Response::Plan(Plan {
            id: self.plans.len() as u64,
            title,
            patch: patch(root, &texts),
            files: u32::try_from(texts.len()).unwrap(),
            notes: self.notes.clone(),
        });
        self.plans.push(texts);
        let pages = self.broken.iter().cloned().map(Box::new);
        let mut responses = vec![plan];
        responses.extend(pages.map(Response::Impact));
        responses
    }

    fn signature(&self, file: PathBuf, line: u32, column: u32) -> Signature {
        Signature {
            name: word_at(&file, line, column),
            location: Location { file, line, column },
            parameters: vec!["id: number".to_owned(), "deep?: boolean".to_owned()],
        }
    }

    fn trust(&self) -> Response {
        Response::Trust {
            typescript: Some("5.9.3".to_owned()),
            is_allowed: self.is_allowed,
        }
    }
}

pub fn problem(file: PathBuf, line: u32, columns: (u32, u32), message: &str) -> Problem {
    Problem {
        start: Location {
            file,
            line,
            column: columns.0,
        },
        end_line: line,
        end_column: columns.1,
        code: 2339,
        message: message.to_owned(),
    }
}

fn refused(reason: &str) -> Response {
    Response::Failed(Failure {
        error: ErrorKind::InvalidRequest,
        message: reason.to_owned(),
    })
}

// Enough for texts where lines only change and never come or go.
fn patch(root: &Path, texts: &Texts) -> String {
    let mut patch = String::new();
    for (file, old, new) in texts {
        let name = file.strip_prefix(root).unwrap().display();
        patch += &format!("diff --git a/{name} b/{name}\n--- a/{name}\n+++ b/{name}\n");
        for (line, (old, new)) in (1..).zip(old.lines().zip(new.lines())) {
            if old != new {
                patch += &format!("@@ -{line} +{line} @@\n-{old}\n+{new}\n");
            }
        }
    }
    patch
}

fn text_of(place: &Location) -> String {
    let text = fs::read_to_string(&place.file).unwrap();
    text.lines()
        .nth(place.line as usize - 1)
        .unwrap()
        .to_owned()
}

fn word_at(file: &Path, line: u32, column: u32) -> String {
    let place = Location {
        file: file.to_owned(),
        line,
        column,
    };
    let text = text_of(&place);
    let rest = text.chars().skip(column as usize - 1);
    rest.take_while(|letter| letter.is_alphanumeric()).collect()
}

fn uses(root: &Path, word: &str) -> Vec<Location> {
    let mut found = Vec::new();
    for name in ["src/orders.ts", "src/users.ts"] {
        let file = root.join(name);
        let text = fs::read_to_string(&file).unwrap_or_default();
        for (index, line) in text.lines().enumerate() {
            let starts = line.match_indices(word);
            let is_whole = |(at, _): &(usize, &str)| {
                let is_letter = |letter: Option<char>| letter.is_some_and(char::is_alphanumeric);
                !is_letter(line[..*at].chars().last())
                    && !is_letter(line[at + word.len()..].chars().next())
            };
            found.extend(starts.filter(is_whole).map(|(at, _)| Location {
                file: file.clone(),
                line: u32::try_from(index + 1).unwrap(),
                column: u32::try_from(at + 1).unwrap(),
            }));
        }
    }
    found
}
