use std::collections::HashSet;
use std::path::PathBuf;

use knockon_engine::{EngineError, Kind};
use knockon_protocol::{GuardLevel, NestGuard, NestRoute};

use crate::apps::{App, Settings, Versions, read_module_paths, read_paths, read_version};
use crate::decorators::{self, Decorator, Decorators};
use crate::modules::{Modules, Source, one_line};
use crate::scope::reach;
use crate::token::Token;
use crate::value::{Place, Value};
use crate::values::Values;

const VERBS: [(&str, &str); 10] = [
    ("Get", "GET"),
    ("Post", "POST"),
    ("Put", "PUT"),
    ("Patch", "PATCH"),
    ("Delete", "DELETE"),
    ("Head", "HEAD"),
    ("Options", "OPTIONS"),
    ("Search", "SEARCH"),
    ("All", "ALL"),
    ("Sse", "GET"),
];

const MESSAGES: [(&str, &str); 2] = [("MessagePattern", "MESSAGE"), ("EventPattern", "EVENT")];

type Found<T> = Result<T, EngineError>;

/// One method of a controller, before it is part of an app.
struct Handler {
    method: &'static str,
    paths: Vec<String>,
    /// Nothing when neither the method nor its controller has one.
    versions: Option<Vec<String>>,
    name: String,
    place: Place,
    guards: Vec<NestGuard>,
}

/// An app as its routes see it.
struct Around<'a> {
    is_app: bool,
    settings: &'a Settings,
    modules: HashSet<&'a Place>,
    guards: Vec<NestGuard>,
}

pub fn read(
    values: &Values<'_>,
    files: &[PathBuf],
    modules: &Modules,
    apps: &[App],
) -> Found<Vec<NestRoute>> {
    let module_paths = read_module_paths(values, files)?;
    let mut around = Vec::new();
    for app in apps {
        if let Some(root) = &app.root {
            let modules_of_app = reach(modules, &[root]).modules;
            around.push((
                app.is_served,
                Around {
                    guards: global_guards(values, modules, &modules_of_app, &app.settings)?,
                    is_app: true,
                    modules: modules_of_app,
                    settings: &app.settings,
                },
            ));
        }
    }
    let plain = Settings::default();
    let alone = Around {
        // Without any app, this is a library and every module counts.
        is_app: apps.is_empty(),
        settings: &plain,
        modules: HashSet::new(),
        guards: Vec::new(),
    };

    let mut routes = Vec::new();
    let mut placed = HashSet::new();
    for module in modules {
        let has_module = |(_, app): &&(bool, Around<'_>)| app.modules.contains(&module.class);
        let mut inside: Vec<_> = around.iter().filter(has_module).collect();
        // Scripts that start the same app don't change where its routes are.
        if inside.iter().any(|(is_served, _)| *is_served) {
            inside.retain(|(is_served, _)| *is_served);
        }
        let mut inside: Vec<_> = inside.into_iter().map(|(_, app)| app).collect();
        if inside.is_empty() {
            inside.push(&alone);
        }
        let module_path = module_paths
            .iter()
            .find(|(class, _)| *class == module.class);
        let module_path = module_path.map_or("", |(_, path)| path);
        for controller in &module.controllers {
            placed.insert(controller.clone());
            for handler in handlers(values, controller)? {
                for app in &inside {
                    add(
                        &mut routes,
                        &handler,
                        app,
                        module_path,
                        Some(module.class.name()),
                    );
                }
            }
        }
    }
    for controller in controllers(values, files)? {
        if !placed.contains(&controller) {
            for handler in handlers(values, &controller)? {
                add(&mut routes, &handler, &alone, "", None);
            }
        }
    }
    routes.sort_by(|one, other| {
        (&one.path, &one.method, &one.handler).cmp(&(&other.path, &other.method, &other.handler))
    });
    routes.dedup();
    Ok(routes)
}

fn controllers(values: &Values<'_>, files: &[PathBuf]) -> Found<Vec<Place>> {
    let mut found = Vec::new();
    for path in files {
        let Some(file) = values.code.file(path)? else {
            continue;
        };
        for class in file.nodes().filter(|node| node.kind() == Kind::Class) {
            let class = Place::new(&file, class);
            if decorators::of(values, &class)?.find("Controller").is_some() {
                found.push(class);
            }
        }
    }
    Ok(found)
}

fn add(
    routes: &mut Vec<NestRoute>,
    handler: &Handler,
    app: &Around<'_>,
    module_path: &str,
    module: Option<String>,
) {
    let is_message = MESSAGES.iter().any(|(_, method)| *method == handler.method);
    let guards: Vec<_> = app.guards.iter().chain(&handler.guards).cloned().collect();
    for path in &handler.paths {
        let (own_path, paths) = if is_message {
            (path.clone(), vec![path.clone()])
        } else {
            let own_path = join(&[module_path, path]);
            let paths = full_paths(app.settings, handler.versions.as_deref(), &own_path);
            (own_path, paths)
        };
        routes.extend(paths.into_iter().map(|path| NestRoute {
            method: handler.method.to_owned(),
            path,
            own_path: own_path.clone(),
            handler: handler.name.clone(),
            location: handler.place.location(),
            in_app: app.is_app && module.is_some(),
            module: module.clone(),
            guards: guards.clone(),
        }));
    }
}

fn full_paths(settings: &Settings, versions: Option<&[String]>, path: &str) -> Vec<String> {
    let is_excluded = settings
        .excluded
        .iter()
        .any(|excluded| fits(excluded, path));
    let prefix = if is_excluded { "" } else { &settings.prefix };
    let Some(Versions {
        prefix: mark,
        default,
    }) = &settings.versions
    else {
        return vec![join(&[prefix, path])];
    };
    let versions = versions.unwrap_or(default);
    if versions.is_empty() {
        return vec![join(&[prefix, path])];
    }
    let versions = versions.iter().map(|version| match version.as_str() {
        "" => String::new(),
        version => format!("{mark}{version}"),
    });
    versions
        .map(|version| join(&[prefix, &version, path]))
        .collect()
}

/// Whether a pattern such as `health` or `files/*path` fits a path.
fn fits(pattern: &str, path: &str) -> bool {
    let pattern = pattern.trim_matches('/');
    let path = path.trim_matches('/');
    match pattern.find(['*', '(', '{']) {
        Some(end) => path.starts_with(pattern[..end].trim_end_matches('/')),
        None => pattern == path,
    }
}

fn join(parts: &[&str]) -> String {
    let parts = parts.iter().flat_map(|part| part.split('/'));
    let parts: Vec<_> = parts.filter(|part| !part.is_empty()).collect();
    format!("/{}", parts.join("/"))
}

fn handlers(values: &Values<'_>, controller: &Place) -> Found<Vec<Handler>> {
    let decorators = decorators::of(values, controller)?;
    let (paths, versions) = match decorators.find("Controller") {
        Some(decorator) => read_controller(values, decorator)?,
        None => (vec![String::new()], None),
    };
    let mut found = Vec::new();
    let mut names = HashSet::new();
    let mut class = Some(controller.clone());
    let mut guards = Vec::new();
    // Controllers also have the routes of the classes they extend.
    while let Some(current) = class {
        if guards.is_empty() {
            let decorators = decorators::of(values, &current)?;
            guards = read_guards(values, &decorators, GuardLevel::Controller)?;
        }
        for method in current
            .node()
            .listed()
            .filter(|node| node.kind() == Kind::Method)
        {
            let place = current.with(method);
            if !names.insert(place.name()) {
                continue;
            }
            let decorators = decorators::of(values, &place)?;
            let own_guards = read_guards(values, &decorators, GuardLevel::Route)?;
            let version = decorators.find("Version");
            let version = version.and_then(|version| version.arguments.first());
            let own = version
                .map(|version| read_version(values, version))
                .transpose()?;
            for decorator in &decorators.all {
                let Some((method, is_message)) = verb(decorator) else {
                    continue;
                };
                let argument = decorator.arguments.first();
                let inner = match argument {
                    Some(argument) if is_message => vec![pattern(values, argument)?],
                    Some(argument) => read_paths(values, argument)?,
                    None => vec![String::new()],
                };
                let joined = |inner: &String| match is_message {
                    true => vec![inner.clone()],
                    false => paths.iter().map(|path| join(&[path, inner])).collect(),
                };
                found.push(Handler {
                    method,
                    paths: inner.iter().flat_map(joined).collect(),
                    versions: own.clone().or_else(|| versions.clone()),
                    name: format!("{}.{}", controller.name(), place.name()),
                    place: place.clone(),
                    guards: own_guards.clone(),
                });
            }
        }
        class = values.base_of(&current)?;
        if found.len() > 1000 {
            break;
        }
    }
    for handler in &mut found {
        handler.guards.splice(0..0, guards.iter().cloned());
    }
    Ok(found)
}

fn verb(decorator: &Decorator) -> Option<(&'static str, bool)> {
    let (list, is_message): (&[(&str, &'static str)], _) = match decorator.package.as_str() {
        "@nestjs/common" => (&VERBS, false),
        "@nestjs/microservices" => (&MESSAGES, true),
        _ => return None,
    };
    let found = list.iter().find(|(name, _)| *name == decorator.name);
    found.map(|(_, method)| (*method, is_message))
}

/// Messages have a text or an object such as `{ cmd: 'sum' }`.
fn pattern(values: &Values<'_>, place: &Place) -> Found<String> {
    Ok(match values.of(place)? {
        Value::Text(text) => text,
        _ => one_line(&place.node().text()),
    })
}

type Controller = (Vec<String>, Option<Vec<String>>);

fn read_controller(values: &Values<'_>, decorator: &Decorator) -> Found<Controller> {
    let nothing = vec![String::new()];
    let Some(argument) = decorator.arguments.first() else {
        return Ok((nothing, None));
    };
    let Value::Object(options) = values.of(argument)? else {
        return Ok((read_paths(values, argument)?, None));
    };
    let paths = options.field("path").map(|path| read_paths(values, path));
    let versions = options
        .field("version")
        .map(|version| read_version(values, version));
    Ok((paths.transpose()?.unwrap_or(nothing), versions.transpose()?))
}

fn read_guards(
    values: &Values<'_>,
    decorators: &Decorators,
    level: GuardLevel,
) -> Found<Vec<NestGuard>> {
    let mut guards = Vec::new();
    for decorator in decorators
        .all
        .iter()
        .filter(|decorator| decorator.is_nest("UseGuards"))
    {
        for argument in &decorator.arguments {
            guards.push(guard(values, argument, level)?);
        }
    }
    Ok(guards)
}

fn guard(values: &Values<'_>, place: &Place, level: GuardLevel) -> Found<NestGuard> {
    let node = place.node();
    // `new Guard()` is known by its class, and `AuthGuard('jwt')` by what it says.
    let class = match values.of(place)? {
        Value::Instance(class) => *class,
        value => value,
    };
    let is_call = node.kind() == Kind::Call;
    let (name, location) = match class {
        Value::Class(class) if is_call => (one_line(&node.text()), Some(class.location())),
        Value::Class(class) => (class.name(), Some(class.location())),
        Value::Library { name, .. } if !is_call => (name, None),
        _ => (one_line(&node.text()), None),
    };
    Ok(NestGuard {
        name,
        location,
        level,
    })
}

fn global_guards(
    values: &Values<'_>,
    modules: &Modules,
    inside: &HashSet<&Place>,
    settings: &Settings,
) -> Found<Vec<NestGuard>> {
    let mut guards = Vec::new();
    for argument in &settings.guards {
        guards.push(guard(values, argument, GuardLevel::App)?);
    }
    for module in modules
        .iter()
        .filter(|module| inside.contains(&module.class))
    {
        for provider in &module.providers {
            let is_guard = matches!(&provider.token, Token::Library { package, name } if package == "@nestjs/core" && name == "APP_GUARD");
            if !is_guard {
                continue;
            }
            guards.push(match &provider.source {
                Source::Class(class) => NestGuard {
                    name: class.name(),
                    location: Some(class.location()),
                    level: GuardLevel::App,
                },
                Source::Existing(place) => guard(values, place, GuardLevel::App)?,
                source => NestGuard {
                    name: source.name(),
                    location: Some(provider.place.location()),
                    level: GuardLevel::App,
                },
            });
        }
    }
    Ok(guards)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths_get_their_prefix_and_version() {
        let settings = Settings {
            prefix: "api/".to_owned(),
            excluded: vec!["health".to_owned(), "files/*path".to_owned()],
            versions: Some(Versions {
                prefix: "v".to_owned(),
                default: vec!["1".to_owned()],
            }),
            guards: Vec::new(),
        };
        let paths = |versions: Option<&[String]>, path| full_paths(&settings, versions, path);
        assert_eq!(paths(None, "/users/:id"), ["/api/v1/users/:id"]);
        let both = ["2".to_owned(), String::new()];
        assert_eq!(
            paths(Some(&both), "/users"),
            ["/api/v2/users", "/api/users"]
        );
        assert_eq!(paths(None, "/health"), ["/v1/health"]);
        assert_eq!(paths(None, "/files/a"), ["/v1/files/a"]);
        assert_eq!(full_paths(&Settings::default(), None, "/"), ["/"]);
    }
}
