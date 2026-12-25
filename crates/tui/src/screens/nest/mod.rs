//! What a NestJS project is made of: its routes, modules and providers.

mod draw;
mod entries;

use knockon_protocol::{Location, NestPage, Query};
use ratatui::crossterm::event::{KeyCode, KeyEvent};

use self::entries::{Entry, Row};
use super::Focus;
use crate::effect::Effect;
use crate::questions::Topic;
use crate::widgets::{Input, List, Step};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Shown {
    #[default]
    Routes,
    Modules,
    Providers,
}

#[derive(Debug)]
pub struct Nest {
    pub focus: Focus,
    shown: Shown,
    found: NestPage,
    incoming: NestPage,
    is_running: bool,
    /// Files changed since the last question.
    is_outdated: bool,
    failure: Option<String>,
    filter: Input,
    is_typing: bool,
    entries: Vec<Entry>,
    list: List,
    details: List,
    rows: Vec<Row>,
}

impl Default for Nest {
    fn default() -> Self {
        Self {
            focus: Focus::List,
            shown: Shown::Routes,
            found: NestPage::default(),
            incoming: NestPage::default(),
            is_running: false,
            is_outdated: true,
            failure: None,
            filter: Input::default(),
            is_typing: false,
            entries: Vec::new(),
            list: List::default(),
            details: List::default(),
            rows: Vec::new(),
        }
    }
}

impl Nest {
    pub fn expire(&mut self) {
        self.is_outdated = true;
    }

    /// Asks again after an edit. What is on screen stays until the new answer is complete.
    pub fn update(&mut self) -> Vec<Effect> {
        if !self.is_outdated {
            return Vec::new();
        }
        self.is_outdated = false;
        self.is_running = true;
        self.failure = None;
        self.incoming = NestPage::default();
        vec![Effect::Ask(Topic::Nest, Query::Nest)]
    }

    pub fn restart(&mut self) {
        self.incoming = NestPage::default();
    }

    pub fn fail(&mut self, reason: String) {
        self.is_running = false;
        self.failure = Some(reason);
    }

    pub fn add(&mut self, page: NestPage) {
        self.incoming.modules.extend(page.modules);
        self.incoming.routes.extend(page.routes);
        self.incoming.missing.extend(page.missing);
        self.incoming.last = page.last;
        self.is_running = !page.last;
        if page.last {
            self.found = std::mem::take(&mut self.incoming);
            self.arrange();
        }
    }

    /// How many classes can't be created, for the number beside the screen's name.
    pub fn count(&self) -> usize {
        self.found.missing.len()
    }

    /// Whether letters are text for the filter, and not keys.
    pub fn is_typing(&self) -> bool {
        self.is_typing
    }

    pub fn paste(&mut self, text: &str) {
        self.filter.insert(text);
        self.arrange_from_top();
    }

    fn arrange(&mut self) {
        let entries = match self.shown {
            Shown::Routes => entries::routes(&self.found),
            Shown::Modules => entries::modules(&self.found),
            Shown::Providers => entries::providers(&self.found),
        };
        let filter = self.filter.text().to_lowercase();
        let words: Vec<_> = filter.split_whitespace().collect();
        let fits = |entry: &Entry| {
            let text = entry.searchable.to_lowercase();
            words.iter().all(|word| text.contains(word))
        };
        self.entries = entries.into_iter().filter(fits).collect();
        self.list.clamp(self.entries.len());
        self.show_details();
    }

    fn arrange_from_top(&mut self) {
        self.list = List::default();
        self.arrange();
    }

    fn show_details(&mut self) {
        let entry = self.entries.get(self.list.selected);
        self.rows = entry.map_or_else(Vec::new, |entry| entries::details(&self.found, entry));
        self.details = List::default();
        self.leave_titles(false);
    }

    fn leave_titles(&mut self, is_going_up: bool) {
        let rows = &self.rows;
        let is_title = |index: usize| !matches!(rows[index], Row::Place { .. });
        self.details.leave_titles(rows.len(), is_going_up, is_title);
    }

    fn place(&self) -> Option<Location> {
        if self.focus == Focus::List {
            return Some(self.entries.get(self.list.selected)?.location.clone());
        }
        match self.rows.get(self.details.selected)? {
            Row::Place { location, .. } => location.clone(),
            Row::Heading(..) | Row::Gap => None,
        }
    }

    pub fn press(&mut self, key: &KeyEvent) -> Vec<Effect> {
        if self.is_typing {
            return self.press_in_filter(key);
        }
        match key.code {
            KeyCode::Char('a') => {
                self.shown = match self.shown {
                    Shown::Routes => Shown::Modules,
                    Shown::Modules => Shown::Providers,
                    Shown::Providers => Shown::Routes,
                };
                self.focus = Focus::List;
                self.filter = Input::default();
                self.arrange_from_top();
            }
            KeyCode::Char('/') => {
                self.focus = Focus::List;
                self.is_typing = true;
            }
            KeyCode::Tab | KeyCode::BackTab => {
                self.focus = match self.focus {
                    Focus::List if !self.rows.is_empty() => Focus::Detail,
                    _ => Focus::List,
                };
            }
            KeyCode::Esc if self.focus == Focus::Detail => self.focus = Focus::List,
            KeyCode::Esc => {
                self.filter = Input::default();
                self.arrange_from_top();
            }
            KeyCode::Enter => return self.place().map(Effect::Open).into_iter().collect(),
            KeyCode::Char('e') => {
                let place = self.place();
                let edit = place.map(|Location { file, line, .. }| Effect::Edit { file, line });
                return edit.into_iter().collect();
            }
            _ => {}
        }
        let Some(step) = Step::from_key(key) else {
            return Vec::new();
        };
        if self.focus == Focus::Detail {
            let before = self.details.selected;
            self.details.step(step, self.rows.len());
            self.leave_titles(self.details.selected < before);
        } else {
            self.list.step(step, self.entries.len());
            self.show_details();
        }
        Vec::new()
    }

    fn press_in_filter(&mut self, key: &KeyEvent) -> Vec<Effect> {
        match key.code {
            KeyCode::Enter | KeyCode::Tab => self.is_typing = false,
            KeyCode::Esc => {
                self.is_typing = false;
                self.filter = Input::default();
                self.arrange_from_top();
            }
            KeyCode::Up | KeyCode::Down => {
                if let Some(step) = Step::from_key(key) {
                    self.list.step(step, self.entries.len());
                    self.show_details();
                }
            }
            _ => {
                let before = self.filter.text();
                self.filter.press(key);
                if self.filter.text() != before {
                    self.arrange_from_top();
                }
            }
        }
        Vec::new()
    }

    pub fn hints(&self) -> Vec<(&'static str, &'static str)> {
        if self.is_typing {
            return vec![("enter", "keep"), ("esc", "show all")];
        }
        if self.found.modules.is_empty() && self.found.routes.is_empty() {
            return Vec::new();
        }
        let next = match self.shown {
            Shown::Routes => "modules",
            Shown::Modules => "providers",
            Shown::Providers => "routes",
        };
        let other = match self.focus {
            Focus::List => "details",
            Focus::Detail => "list",
        };
        vec![
            ("enter", "open code"),
            ("a", next),
            ("/", "filter"),
            ("tab", other),
            ("e", "edit"),
        ]
    }
}
