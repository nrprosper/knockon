//! Finds the apps that a project starts, and the settings that change its routes.

use std::path::PathBuf;

use knockon_engine::{EngineError, Kind, Node};

use crate::value::{Object, Place, Value};
use crate::values::{Values, as_text};

#[derive(Clone, Debug)]
pub struct App {
    /// What it starts with, as written.
    pub start: Place,
    pub root: Option<Place>,
    /// Scripts also create an app, but never listen.
    pub is_served: bool,
    pub settings: Settings,
}

#[derive(Clone, Debug, Default)]
pub struct Settings {
    pub prefix: String,
    /// Routes without the prefix.
    pub excluded: Vec<String>,
    pub versions: Option<Versions>,
    /// The arguments of `useGlobalGuards`.
    pub guards: Vec<Place>,
}

/// Versions that are a part of the path.
#[derive(Clone, Debug)]
pub struct Versions {
    pub prefix: String,
    pub default: Vec<String>,
}

const STARTS: [&str; 5] = [
    "create",
    "createMicroservice",
    "createApplicationContext",
    "run",
    "createWithoutRunning",
];

pub fn read(values: &Values<'_>, files: &[PathBuf]) -> Result<Vec<App>, EngineError> {
    let mut apps = Vec::new();
    let mut helpers = Vec::new();
    for path in files {
        let Some(file) = values.code.file(path)? else {
            continue;
        };
        let mut starts = Vec::new();
        let mut settings = Settings::default();
        let mut is_served = false;
        let mut has_settings = false;
        for call in file.nodes().filter(|node| node.kind() == Kind::Call) {
            let Some((owner, method)) = parts_of(call) else {
                continue;
            };
            let call = Place::new(&file, call);
            let method = method.text();
            is_served |= method == "listen";
            if STARTS.contains(&method.as_str()) {
                let owner = values.of(&call.with(owner))?;
                let is_nest = matches!(&owner, Value::Library { name, .. } if ["NestFactory", "CommandFactory"].contains(&name.as_str()));
                let first = call.node().arguments().first().copied();
                starts.extend(first.filter(|_| is_nest).map(|first| call.with(first)));
            } else {
                has_settings |= read_setting(values, &call, &method, &mut settings)?;
            }
        }
        if starts.is_empty() && has_settings {
            helpers.push((path.clone(), settings));
            continue;
        }
        for start in starts {
            let root = root_of(values, &values.of(&start)?)?;
            apps.push(App {
                start,
                root,
                is_served: is_served || has_settings,
                settings: settings.clone(),
            });
        }
    }
    use_helpers(values, &mut apps, helpers)?;
    Ok(apps)
}

fn parts_of(call: Node<'_>) -> Option<(Node<'_>, Node<'_>)> {
    let callee = call.parts().next()?;
    let parts: Vec<_> = callee.parts().collect();
    match parts.as_slice() {
        [owner, .., method] if callee.kind() == Kind::Member => Some((*owner, *method)),
        _ => None,
    }
}

fn root_of(values: &Values<'_>, start: &Value) -> Result<Option<Place>, EngineError> {
    Ok(match start {
        Value::Class(class) => Some(class.clone()),
        Value::Object(object) => match object.field("module") {
            Some(module) => match values.of(module)? {
                Value::Class(class) => Some(class),
                _ => None,
            },
            None => None,
        },
        _ => None,
    })
}

/// Some apps keep their settings in a function of another file.
fn use_helpers(
    values: &Values<'_>,
    apps: &mut [App],
    helpers: Vec<(PathBuf, Settings)>,
) -> Result<(), EngineError> {
    let is_only_app = apps.len() == 1;
    for (path, settings) in helpers {
        for app in &mut *apps {
            let mut uses = is_only_app;
            for import in app.start.file.imports.values() {
                uses = uses || values.code.leads_to(&app.start.file, import, &path)?;
            }
            if uses {
                app.is_served = true;
                app.settings.add(&settings);
            }
        }
    }
    Ok(())
}

impl Settings {
    fn add(&mut self, other: &Self) {
        if self.prefix.is_empty() {
            self.prefix.clone_from(&other.prefix);
            self.excluded.clone_from(&other.excluded);
        }
        if self.versions.is_none() {
            self.versions.clone_from(&other.versions);
        }
        self.guards.extend(other.guards.iter().cloned());
    }
}

/// Returns whether the call is a setting.
fn read_setting(
    values: &Values<'_>,
    call: &Place,
    method: &str,
    settings: &mut Settings,
) -> Result<bool, EngineError> {
    let arguments = call.node().arguments().into_iter();
    let arguments: Vec<_> = arguments.map(|argument| call.with(argument)).collect();
    match method {
        "setGlobalPrefix" => {
            if let Some(prefix) = arguments.first() {
                settings.prefix = as_text(&values.of(prefix)?);
            }
            let options = arguments.get(1).map(|options| values.of(options));
            if let Some(Value::Object(options)) = options.transpose()?
                && let Some(excluded) = options.field("exclude")
            {
                for item in values.list(excluded)?.items {
                    settings.excluded.push(match values.of(&item)? {
                        Value::Object(route) => text_field(values, &route, "path")?,
                        value => as_text(&value),
                    });
                }
            }
        }
        "enableVersioning" => {
            let options = arguments.first().map(|options| values.of(options));
            settings.versions = match options.transpose()? {
                Some(Value::Object(options)) => read_versions(values, &options)?,
                _ => Some(Versions::usual()),
            };
        }
        "useGlobalGuards" => settings.guards.extend(arguments),
        _ => return Ok(false),
    }
    Ok(true)
}

impl Versions {
    fn usual() -> Self {
        Self {
            prefix: "v".to_owned(),
            default: Vec::new(),
        }
    }
}

fn read_versions(values: &Values<'_>, options: &Object) -> Result<Option<Versions>, EngineError> {
    let kind = options.field("type").map(|kind| kind.node().text());
    if kind.is_some_and(|kind| !kind.ends_with(".URI")) {
        return Ok(None);
    }
    let mut versions = Versions::usual();
    if let Some(prefix) = options.field("prefix") {
        versions.prefix = match values.of(prefix)? {
            Value::Nothing => String::new(),
            prefix => as_text(&prefix),
        };
    }
    if let Some(default) = options.field("defaultVersion") {
        versions.default = read_version(values, default)?;
    }
    Ok(Some(versions))
}

/// One version or more. An empty text means that no version is needed.
pub fn read_version(values: &Values<'_>, place: &Place) -> Result<Vec<String>, EngineError> {
    texts(values, place, |value| match value {
        Value::Library { name, .. } if name == "VERSION_NEUTRAL" => String::new(),
        value => as_text(value),
    })
}

/// One path or more.
pub fn read_paths(values: &Values<'_>, place: &Place) -> Result<Vec<String>, EngineError> {
    texts(values, place, as_text)
}

fn texts(
    values: &Values<'_>,
    place: &Place,
    text: impl Fn(&Value) -> String,
) -> Result<Vec<String>, EngineError> {
    match values.of(place)? {
        Value::Nothing => Ok(vec![String::new()]),
        Value::List(list) => {
            let items = list.items.iter().map(|item| Ok(text(&values.of(item)?)));
            items.collect()
        }
        value => Ok(vec![text(&value)]),
    }
}

fn text_field(values: &Values<'_>, object: &Object, name: &str) -> Result<String, EngineError> {
    match object.field(name) {
        Some(field) => Ok(as_text(&values.of(field)?)),
        None => Ok(String::new()),
    }
}

/// The paths that `RouterModule.register()` puts before the controllers of a module.
pub fn read_module_paths(
    values: &Values<'_>,
    files: &[PathBuf],
) -> Result<Vec<(Place, String)>, EngineError> {
    let mut found = Vec::new();
    for path in files {
        let Some(file) = values.code.file(path)? else {
            continue;
        };
        if !file.imports.contains_key("RouterModule") {
            continue;
        }
        for call in file.nodes().filter(|node| node.kind() == Kind::Call) {
            let is_register = parts_of(call).is_some_and(|(owner, method)| {
                owner.text() == "RouterModule" && method.text() == "register"
            });
            if let Some(tree) = call.arguments().first().filter(|_| is_register) {
                read_tree(values, &Place::new(&file, *tree), "", &mut found, 0)?;
            }
        }
    }
    Ok(found)
}

fn read_tree(
    values: &Values<'_>,
    tree: &Place,
    above: &str,
    found: &mut Vec<(Place, String)>,
    depth: usize,
) -> Result<(), EngineError> {
    for item in values.list(tree)?.items {
        match values.of(&item)? {
            Value::Class(module) => found.push((module, above.to_owned())),
            Value::Object(branch) => {
                let path = format!("{above}/{}", text_field(values, &branch, "path")?);
                let module = branch.field("module").map(|module| values.of(module));
                if let Some(Value::Class(module)) = module.transpose()? {
                    found.push((module, path.clone()));
                }
                if let Some(children) = branch.field("children").filter(|_| depth < 8) {
                    read_tree(values, children, &path, found, depth + 1)?;
                }
            }
            _ => {}
        }
    }
    Ok(())
}
