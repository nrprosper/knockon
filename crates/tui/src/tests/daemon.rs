use std::fs;
use std::path::{Path, PathBuf};

use knockon_protocol::{
    ClientMessage, Confirmation, ErrorKind, Failure, ImpactPage, ImpactScope, Location, NestPage,
    OutlineSymbol, Problem, ProblemsPage, Query, Response, ServerMessage, Symbol, SymbolKind,
    UsagesPage,
};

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
            Query::Outline { .. } => {
                let names = [
                    ("Users", SymbolKind::Class, 1, 0),
                    ("find", SymbolKind::Method, 2, 1),
                ];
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
            Query::Status | Query::Unknown => Vec::new(),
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
