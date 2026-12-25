use knockon_protocol::{MissingProvider, NestModule, NestPage, NestProvider, NestRoute};
use serde::Serialize;

use super::Answer;
use super::impact::write_missing;
use crate::NestPart;
use crate::text::Text;

/// A provider, and the module that has it.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Provider {
    pub module: String,
    #[serde(flatten)]
    pub provider: NestProvider,
}

/// Keeps what mentions every word, in any case.
pub fn pick(part: NestPart, app: NestPage, words: &str) -> Answer {
    let words: Vec<_> = words.split_whitespace().map(str::to_lowercase).collect();
    let fits = |texts: &[&str]| {
        let text = texts.join(" ").to_lowercase();
        words.iter().all(|word| text.contains(word))
    };
    let mut missing = app.missing;
    missing.retain(|missing| fits(&[&missing.class, &missing.needs, &missing.module]));
    match part {
        NestPart::Routes => {
            let mut routes = app.routes;
            routes.retain(|route| {
                let guards = route.guards.iter().map(|guard| guard.name.as_str());
                let mut texts = vec![&*route.method, &*route.path, &*route.handler];
                texts.extend(route.module.as_deref());
                texts.extend(guards);
                fits(&texts)
            });
            Answer::Routes { routes }
        }
        NestPart::Modules => {
            let mut modules = app.modules;
            modules.retain(|module| fits(&[&module.name]));
            Answer::Modules { modules, missing }
        }
        NestPart::Providers => {
            let providers = app.modules.into_iter().flat_map(|module| {
                let name = module.name;
                module.providers.into_iter().map(move |provider| Provider {
                    module: name.clone(),
                    provider,
                })
            });
            let is_wanted = |found: &Provider| {
                let provider = &found.provider;
                fits(&[&found.module, &provider.token, &provider.implementation])
            };
            Answer::Providers {
                providers: providers.filter(is_wanted).collect(),
                missing,
            }
        }
    }
}

pub fn write_routes(text: &mut Text, routes: &[NestRoute]) {
    if routes.is_empty() {
        return text.line("No route found");
    }
    text.list(routes, |text, route| {
        let place = text.place(&route.location);
        let guards: Vec<_> = route.guards.iter().map(|guard| &*guard.name).collect();
        let guards = match guards.as_slice() {
            [] => "no guards".to_owned(),
            guards => format!("guards: {}", guards.join(", ")),
        };
        let app = if route.in_app { "" } else { "  (in no app)" };
        let (method, path, handler) = (&route.method, &route.path, &route.handler);
        text.line(format!(
            "{method} {path}  {handler}  {place}  {guards}{app}"
        ));
    });
}

pub fn write_modules(text: &mut Text, modules: &[NestModule], missing: &[MissingProvider]) {
    if modules.is_empty() {
        return text.line("No module found");
    }
    text.list(modules, |text, module| {
        let place = text.place(&module.location);
        let global = if module.is_global { "  global" } else { "" };
        let partial = if module.is_partial {
            "  partly known, the rest is decided while the app runs"
        } else {
            ""
        };
        text.line(format!("{}  {place}{global}{partial}", module.name));
        let names = |names: &[knockon_protocol::NestName]| {
            names.iter().map(|name| name.name.clone()).collect()
        };
        let providers = module
            .providers
            .iter()
            .map(|provider| provider.token.clone());
        let parts: [(&str, Vec<String>); 4] = [
            ("imports", names(&module.imports)),
            ("controllers", names(&module.controllers)),
            ("providers", providers.collect()),
            ("exports", module.exports.clone()),
        ];
        for (title, names) in parts {
            if !names.is_empty() {
                text.line(format!("  {title}: {}", names.join(", ")));
            }
        }
    });
    write_broken(text, missing);
}

pub fn write_providers(text: &mut Text, providers: &[Provider], missing: &[MissingProvider]) {
    if providers.is_empty() {
        text.line("No provider found");
    }
    text.list(providers, |text, found| {
        let provider = &found.provider;
        let place = text.place(&provider.location);
        let class = if provider.implementation == provider.token {
            String::new()
        } else {
            format!(" = {}", provider.implementation)
        };
        let exported = if provider.is_exported {
            "  exported"
        } else {
            ""
        };
        let (token, module) = (&provider.token, &found.module);
        text.line(format!("{token}{class} in {module}  {place}{exported}"));
        let users: Vec<_> = provider.used_by.iter().map(|user| &*user.name).collect();
        if !users.is_empty() {
            text.line(format!("  used by: {}", users.join(", ")));
        }
    });
    write_broken(text, missing);
}

fn write_broken(text: &mut Text, missing: &[MissingProvider]) {
    if !missing.is_empty() {
        text.title("Nest can't start without");
        write_missing(text, missing);
    }
}
