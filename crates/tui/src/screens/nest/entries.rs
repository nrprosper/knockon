//! What the lists hold, and what is said about each entry.

use knockon_protocol::{GuardLevel, Location, NestModule, NestName, NestPage, NestRoute};

use crate::text::count;

/// One line of the list on the left.
#[derive(Debug)]
pub struct Entry {
    pub kind: Kind,
    /// What the filter looks at.
    pub searchable: String,
    pub location: Location,
}

/// Holds places in the lists of the answer.
#[derive(Clone, Copy, Debug)]
pub enum Kind {
    Route(usize),
    Module(usize),
    /// A module and one of its providers.
    Provider(usize, usize),
}

#[derive(Debug)]
pub enum Row {
    Heading(&'static str, usize),
    Place {
        text: String,
        note: String,
        location: Option<Location>,
        is_bad: bool,
    },
    Gap,
}

pub fn routes(found: &NestPage) -> Vec<Entry> {
    let routes = found.routes.iter().enumerate();
    let entry = |(index, route): (usize, &NestRoute)| Entry {
        kind: Kind::Route(index),
        searchable: format!("{} {} {}", route.method, route.path, route.handler),
        location: route.location.clone(),
    };
    routes.map(entry).collect()
}

pub fn modules(found: &NestPage) -> Vec<Entry> {
    let modules = found.modules.iter().enumerate();
    let entry = |(index, module): (usize, &NestModule)| Entry {
        kind: Kind::Module(index),
        searchable: module.name.clone(),
        location: module.location.clone(),
    };
    modules.map(entry).collect()
}

pub fn providers(found: &NestPage) -> Vec<Entry> {
    let mut entries = Vec::new();
    for (index, module) in found.modules.iter().enumerate() {
        for (number, provider) in module.providers.iter().enumerate() {
            let (token, class) = (&provider.token, &provider.implementation);
            entries.push(Entry {
                kind: Kind::Provider(index, number),
                searchable: format!("{token} {class} {}", module.name),
                location: provider.location.clone(),
            });
        }
    }
    let name = |entry: &Entry| entry.searchable.to_lowercase();
    entries.sort_by_cached_key(name);
    entries
}

pub fn details(found: &NestPage, entry: &Entry) -> Vec<Row> {
    let mut rows = Rows(Vec::new());
    match entry.kind {
        Kind::Route(index) => describe_route(&mut rows, found, &found.routes[index]),
        Kind::Module(index) => describe_module(&mut rows, found, &found.modules[index]),
        Kind::Provider(module, provider) => {
            describe_provider(&mut rows, &found.modules[module], provider);
        }
    }
    rows.0
}

struct Rows(Vec<Row>);

impl Rows {
    fn section(&mut self, title: &'static str, rows: Vec<Row>) {
        if rows.is_empty() {
            return;
        }
        if !self.0.is_empty() {
            self.0.push(Row::Gap);
        }
        self.0.push(Row::Heading(title, rows.len()));
        self.0.extend(rows);
    }
}

fn place(text: impl Into<String>, note: impl Into<String>, location: Option<Location>) -> Row {
    Row::Place {
        text: text.into(),
        note: note.into(),
        location,
        is_bad: false,
    }
}

fn names(names: &[NestName]) -> Vec<Row> {
    let rows = names.iter().map(|name| {
        let note = if name.location.is_none() {
            "library"
        } else {
            ""
        };
        place(name.name.as_str(), note, name.location.clone())
    });
    rows.collect()
}

fn describe_route(rows: &mut Rows, found: &NestPage, route: &NestRoute) {
    let handler = place(route.handler.as_str(), "", Some(route.location.clone()));
    rows.section("Handler", vec![handler]);
    let guards = route.guards.iter().map(|guard| {
        let level = match guard.level {
            GuardLevel::App => "whole app",
            GuardLevel::Controller => "whole controller",
            GuardLevel::Route => "this route",
        };
        place(guard.name.as_str(), level, guard.location.clone())
    });
    rows.section("Guards, in the order they run", guards.collect());
    let module = route.module.as_ref().and_then(|name| {
        let mut modules = found.modules.iter();
        let has = |module: &&NestModule| {
            let controller = route.handler.split('.').next().unwrap_or_default();
            let mut controllers = module.controllers.iter();
            module.name == *name && controllers.any(|other| other.name == controller)
        };
        modules.find(has)
    });
    let note = if route.in_app { "" } else { "not in an app" };
    let module = module
        .map(|module| place(module.name.as_str(), note, Some(module.location.clone())))
        .unwrap_or_else(|| place("No module has this controller", "", None));
    rows.section("Module", vec![module]);
}

fn describe_module(rows: &mut Rows, found: &NestPage, module: &NestModule) {
    let missing = found.missing.iter();
    let missing = missing.filter(|missing| missing.module == module.name);
    let missing = missing.map(|missing| Row::Place {
        text: format!("{} for {}", missing.needs, missing.class),
        note: String::new(),
        location: Some(missing.location.clone()),
        is_bad: true,
    });
    rows.section("Missing", missing.collect());
    rows.section("Controllers", names(&module.controllers));
    let providers = module.providers.iter().map(|provider| {
        let text = if provider.token == provider.implementation {
            provider.token.clone()
        } else {
            format!("{}  {}", provider.token, provider.implementation)
        };
        let note = if provider.is_exported { "exported" } else { "" };
        place(text, note, Some(provider.location.clone()))
    });
    rows.section("Providers", providers.collect());
    rows.section("Imports", names(&module.imports));
    let users = found.modules.iter().filter(|other| {
        let mut imports = other.imports.iter();
        imports.any(|import| import.location.as_ref() == Some(&module.location))
    });
    let users = users.map(|other| place(other.name.as_str(), "", Some(other.location.clone())));
    rows.section("Imported by", users.collect());
}

fn describe_provider(rows: &mut Rows, module: &NestModule, index: usize) {
    let provider = &module.providers[index];
    let class = place(
        provider.implementation.as_str(),
        "",
        Some(provider.location.clone()),
    );
    rows.section("Made with", vec![class]);
    let note = if provider.is_exported {
        "exported"
    } else {
        "only inside the module"
    };
    let home = place(module.name.as_str(), note, Some(module.location.clone()));
    rows.section("Module", vec![home]);
    rows.section("Used by", names(&provider.used_by));
}

/// The few words on the right side of an entry.
pub fn note(found: &NestPage, kind: Kind) -> String {
    match kind {
        Kind::Route(index) => {
            let route = &found.routes[index];
            match route.guards.len() {
                _ if !route.in_app => "not in an app".to_owned(),
                0 => String::new(),
                guards => count(guards, "guard"),
            }
        }
        Kind::Module(index) => {
            let module = &found.modules[index];
            let mut parts = Vec::new();
            if module.is_global {
                parts.push("global".to_owned());
            }
            if module.is_partial {
                parts.push("partly known".to_owned());
            }
            if !module.providers.is_empty() {
                parts.push(count(module.providers.len(), "provider"));
            }
            parts.join("  ")
        }
        Kind::Provider(module, index) => {
            let provider = &found.modules[module].providers[index];
            match provider.used_by.len() {
                0 => String::new(),
                users => count(users, "user"),
            }
        }
    }
}
