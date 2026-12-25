//! Connects what classes ask for with the modules that provide it.

use std::collections::{HashMap, HashSet};

use knockon_engine::EngineError;
use knockon_protocol::{MissingProvider, NestName};

use crate::apps::App;
use crate::modules::{Export, Import, Module, Modules, UsedBy};
use crate::token::Token;
use crate::value::Place;
use crate::values::Values;
use crate::wants::Wants;

/// Whether a class gets what it asks for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Answer {
    Found,
    /// Some module can't be fully read.
    Unknown,
    /// Only a library could have it.
    Library,
    Missing,
}

/// One thing that a class asks for in one module.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Need {
    pub wanted: MissingProvider,
    pub answer: Answer,
}

#[derive(Debug, Default)]
pub struct Wiring {
    pub needs: Vec<Need>,
    pub used_by: UsedBy,
    pub is_partial: bool,
}

/// The modules that one app starts.
pub struct Reach<'a> {
    pub modules: HashSet<&'a Place>,
    has_library: bool,
    is_complete: bool,
}

pub fn reach<'a>(modules: &'a Modules, roots: &[&'a Place]) -> Reach<'a> {
    let by_class: HashMap<_, _> = modules
        .iter()
        .map(|module| (&module.class, module))
        .collect();
    let mut found = Reach {
        modules: HashSet::new(),
        has_library: false,
        is_complete: true,
    };
    let mut next = roots.to_vec();
    while let Some(class) = next.pop() {
        if !found.modules.insert(class) {
            continue;
        }
        let Some(module) = by_class.get(class) else {
            found.is_complete = false;
            continue;
        };
        found.is_complete &= !module.unknown.imports;
        for import in &module.imports {
            found.has_library |= import.own().is_none();
            next.extend(import.own());
        }
    }
    found
}

/// Modules that no other module imports.
fn outermost(modules: &Modules) -> Vec<&Place> {
    let imported: HashSet<_> = modules
        .iter()
        .flat_map(|module| module.imports.iter().filter_map(Import::own))
        .collect();
    let classes = modules.iter().map(|module| &module.class);
    classes.filter(|class| !imported.contains(class)).collect()
}

pub fn connect(
    values: &Values<'_>,
    modules: &Modules,
    apps: &[App],
) -> Result<Wiring, EngineError> {
    let mut roots: Vec<_> = apps.iter().filter_map(|app| app.root.as_ref()).collect();
    let mut seen = HashSet::new();
    roots.retain(|root| seen.insert(*root));
    let mut starts: Vec<_> = roots.iter().map(|root| (vec![*root], true)).collect();
    let started: HashSet<_> = starts
        .iter()
        .flat_map(|(roots, _)| reach(modules, roots).modules)
        .collect();
    // Modules outside every app aren't started, so nothing is missing in them.
    let others = outermost(modules).into_iter();
    let others: Vec<_> = others.filter(|class| !started.contains(class)).collect();
    if !others.is_empty() {
        starts.push((others, roots.is_empty()));
    }

    let mut wiring = Wiring::default();
    let wants = Wants::default();
    let mut created = HashMap::new();
    for module in modules {
        created.insert(&module.class, wants.of_module(values, module)?);
    }
    let mut known = HashSet::new();
    for (roots, is_started) in starts {
        let scope = Scope::new(modules, reach(modules, &roots));
        wiring.is_partial |= is_started && !scope.reach.is_complete;
        for module in modules {
            if !scope.reach.modules.contains(&module.class) {
                continue;
            }
            for created in &created[&module.class] {
                for want in created.wants.iter() {
                    let (answer, provider) = scope.find(module, &want.token);
                    if let Some(provider) = provider {
                        let key = (provider.class.clone(), want.token.clone());
                        let user = NestName {
                            name: created.name.clone(),
                            location: Some(created.place.location()),
                        };
                        let users = wiring.used_by.entry(key).or_default();
                        if !users.contains(&user) {
                            users.push(user);
                        }
                    }
                    let need = Need {
                        wanted: MissingProvider {
                            class: created.name.clone(),
                            needs: want.token.to_string(),
                            module: module.class.name(),
                            location: want.place.file.location(want.place.node()),
                        },
                        answer: if is_started {
                            answer
                        } else {
                            answer.min(Answer::Unknown)
                        },
                    };
                    if known.insert((need.wanted.clone(), need.answer)) {
                        wiring.needs.push(need);
                    }
                }
            }
        }
    }
    Ok(wiring)
}

struct Scope<'a> {
    by_class: HashMap<&'a Place, &'a Module>,
    globals: Vec<&'a Module>,
    reach: Reach<'a>,
}

/// What was met on the way to a provider.
#[derive(Default)]
struct Search<'a> {
    found: Option<&'a Module>,
    seen: HashSet<&'a Place>,
    is_unsure: bool,
    has_library: bool,
}

impl<'a> Scope<'a> {
    fn new(modules: &'a Modules, reach: Reach<'a>) -> Self {
        // If part of the app is unknown, any global module may be in it.
        let is_global = |module: &&Module| {
            module.is_global && (!reach.is_complete || reach.modules.contains(&module.class))
        };
        Self {
            by_class: modules
                .iter()
                .map(|module| (&module.class, module))
                .collect(),
            globals: modules.iter().filter(is_global).collect(),
            reach,
        }
    }

    fn find(&self, module: &'a Module, token: &Token) -> (Answer, Option<&'a Module>) {
        match token {
            Token::Unknown => return (Answer::Unknown, None),
            Token::Class(class) if *class == module.class => return (Answer::Found, None),
            // Nest brings these itself.
            Token::Library { package, .. }
                if ["@nestjs/common", "@nestjs/core"].contains(&package.as_str()) =>
            {
                return (Answer::Found, None);
            }
            _ => {}
        }
        if has(module, token) {
            return (Answer::Found, Some(module));
        }
        let mut search = Search {
            is_unsure: module.unknown.providers || module.unknown.imports,
            ..Search::default()
        };
        for import in &module.imports {
            self.search_import(import, token, &mut search);
        }
        for global in &self.globals {
            self.search_exports(global, token, &mut search);
        }
        let is_own = matches!(token, Token::Class(_));
        let answer = match &search {
            Search { found: Some(_), .. } => Answer::Found,
            search if search.is_unsure => Answer::Unknown,
            search if !is_own && (search.has_library || self.reach.has_library) => Answer::Library,
            _ if !is_own && !self.reach.is_complete => Answer::Library,
            _ => Answer::Missing,
        };
        (answer, search.found)
    }

    fn search_import(&self, import: &'a Import, token: &Token, search: &mut Search<'a>) {
        match import {
            Import::Library { .. } => search.has_library = true,
            Import::Own(class) => match self.by_class.get(class) {
                Some(module) => self.search_exports(module, token, search),
                None => search.is_unsure = true,
            },
        }
    }

    fn search_exports(&self, module: &'a Module, token: &Token, search: &mut Search<'a>) {
        if search.found.is_some() || !search.seen.insert(&module.class) {
            return;
        }
        search.is_unsure |= module.unknown.exports;
        for export in &module.exports {
            match export {
                Export::Token(exported) if exported == token => {
                    if has(module, token) {
                        search.found = Some(module);
                        return;
                    }
                    for import in &module.imports {
                        self.search_import(import, token, search);
                    }
                    search.is_unsure |= search.found.is_none();
                }
                Export::Token(Token::Library { package, name }) => {
                    let import = Import::Library {
                        package: package.clone(),
                        name: name.clone(),
                    };
                    search.has_library |= module.imports.contains(&import);
                }
                Export::Token(_) => {}
                Export::Module(class) => match self.by_class.get(class) {
                    Some(module) => self.search_exports(module, token, search),
                    None => search.is_unsure = true,
                },
            }
        }
    }
}

fn has(module: &Module, token: &Token) -> bool {
    module
        .providers
        .iter()
        .any(|provider| provider.token == *token)
}
