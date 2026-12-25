//! What happens with the daemon's answers.

use knockon_protocol::{Confirmation, ErrorKind, Location, Query, Response};

use crate::app::{App, Message, Page};
use crate::dialogs::{Check, Dialog};
use crate::effect::Effect;
use crate::questions::Topic;
use crate::screens::PlacesPage;

/// A name that the user asked about.
#[derive(Debug)]
pub struct Lookup {
    name: String,
    place: Location,
    query: Query,
}

impl App {
    pub fn find(&mut self, name: String, place: Location, query: Query) -> Vec<Effect> {
        if matches!(query, Query::Usages { .. }) {
            return self.show_places(format!("Usages of {name}"), query);
        }
        self.lookup = Some(Lookup {
            name,
            place,
            query: query.clone(),
        });
        vec![Effect::Ask(Topic::Definition, query)]
    }

    fn show_places(&mut self, title: String, query: Query) -> Vec<Effect> {
        let mut page = PlacesPage::new(title, query);
        let effects = page.refresh();
        self.pages.push(Page::Places(page));
        effects
    }

    pub fn hear_answer(&mut self, topic: Topic, response: Response) -> Vec<Effect> {
        match (topic, response) {
            (Topic::Plan, Response::Failed(failure)) => self.show_failed_plan(failure),
            (Topic::Apply, Response::Failed(failure)) => return self.show_failed_write(failure),
            (_, Response::Failed(failure)) => {
                if topic == Topic::Problems {
                    self.problems.stop();
                }
                if topic == Topic::Impact {
                    self.impact.fail(failure.message);
                    return Vec::new();
                }
                if topic == Topic::Nest {
                    self.nest.fail(failure.message);
                    return Vec::new();
                }
                if topic == Topic::Commit {
                    if let Some(Dialog::Commit { check, .. }) = &mut self.dialog {
                        *check = Check::Failed;
                    }
                    return Vec::new();
                }
                if topic == Topic::Confirm {
                    return self.problems.show_confirmation(Confirmation {
                        reason: Some(failure.message),
                        ..Confirmation::default()
                    });
                }
                if let (Topic::Symbols, Some(finder)) = (topic, &mut self.finder) {
                    finder.stop();
                }
                if failure.error != ErrorKind::Cancelled {
                    self.message = Some(Message::Problem(failure.message));
                }
            }
            (Topic::Definition, Response::Places { locations }) => return self.go_to(locations),
            (Topic::Places, Response::Usages(page)) => {
                if let Some(Page::Places(places)) = self.pages.last_mut() {
                    return places.add(page.locations, page.total, page.last);
                }
            }
            (Topic::Places, Response::Places { locations }) => {
                if let Some(Page::Places(places)) = self.pages.last_mut() {
                    let total = u32::try_from(locations.len()).unwrap_or(u32::MAX);
                    return places.add(locations, total, true);
                }
            }
            (Topic::Declaration, Response::Places { locations }) => {
                if let Some(Page::Places(places)) = self.pages.last_mut() {
                    places.show_declarations(locations);
                }
            }
            (Topic::Describe, Response::Description { text }) => {
                if let Some(Page::Code(page)) = self.pages.last_mut() {
                    page.show_description(text);
                }
            }
            (
                Topic::Symbols,
                Response::Symbols {
                    symbols,
                    is_partial,
                },
            ) => {
                if let Some(finder) = &mut self.finder {
                    return finder.show_symbols(symbols, is_partial);
                }
            }
            (Topic::Outline, Response::Outline { symbols }) => {
                if let Some(finder) = &mut self.finder {
                    return finder.show_outline(symbols);
                }
            }
            (Topic::Problems, Response::Problems(page)) => {
                let is_last = page.last;
                let mut effects = self.problems.add(page);
                if is_last && self.is_showing_problems() {
                    effects.extend(self.problems.confirm());
                }
                return effects;
            }
            (Topic::Impact, Response::Impact(page)) => return self.impact.add(*page),
            (Topic::Plan, Response::Plan(plan)) => {
                if let Some(page) = self.open_preview() {
                    page.show(plan);
                }
            }
            (Topic::Plan, Response::Impact(found)) => {
                if let Some(page) = self.open_preview() {
                    page.add(*found);
                }
            }
            (Topic::Signature, Response::Signature(signature)) => self.show_signature(signature),
            (Topic::Apply, Response::Applied(applied)) => return self.show_applied(&applied),
            (Topic::Nest, Response::Nest(page)) => self.nest.add(page),
            (Topic::Commit, Response::Impact(page)) => {
                if let Some(Dialog::Commit { check, .. }) = &mut self.dialog {
                    check.add(*page);
                }
            }
            (Topic::Confirm, Response::Confirmed(confirmation)) => {
                return self.problems.show_confirmation(confirmation);
            }
            (
                Topic::Trust,
                Response::Trust {
                    typescript,
                    is_allowed,
                },
            ) => {
                self.is_trusted = is_allowed;
                self.problems.set_trust(typescript.clone(), is_allowed);
                if let (Some(version), None) = (typescript, is_allowed)
                    && self.is_showing_problems()
                    && self.dialog.is_none()
                {
                    self.dialog = Some(Dialog::Trust(version));
                }
                return self.problems.confirm();
            }
            (
                Topic::Allowed,
                Response::Trust {
                    typescript,
                    is_allowed,
                },
            ) => {
                self.is_trusted = is_allowed;
                if is_allowed == Some(true) {
                    self.problems.set_trust(typescript, is_allowed);
                }
            }
            (Topic::Tests, Response::Outline { symbols }) => {
                return self.show_tests_of_file(&symbols);
            }
            _ => {}
        }
        Vec::new()
    }

    fn go_to(&mut self, mut found: Vec<Location>) -> Vec<Effect> {
        let Some(Lookup { name, place, query }) = self.lookup.take() else {
            return Vec::new();
        };
        let is_definition = matches!(query, Query::Definition { .. });
        // On the declaration itself, the interesting question is who uses it.
        if is_definition && found.contains(&place) {
            let Location { file, line, column } = place;
            let query = Query::Usages { file, line, column };
            return self.show_places(format!("Usages of {name}"), query);
        }
        match found.len() {
            0 => {
                let text = if is_definition {
                    format!("No definition of {name} was found")
                } else {
                    format!("Nothing implements {name}")
                };
                self.message = Some(Message::Problem(text));
                Vec::new()
            }
            1 => found.pop().map(Effect::Open).into_iter().collect(),
            _ if is_definition => self.show_places(format!("Definitions of {name}"), query),
            _ => self.show_places(format!("Implementations of {name}"), query),
        }
    }
}
