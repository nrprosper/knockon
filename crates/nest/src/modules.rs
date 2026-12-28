use std::collections::{HashMap, HashSet};
use std::path::PathBuf;

use knockon_engine::{EngineError, Kind};
use knockon_protocol::{NestModule, NestName, NestProvider};

use crate::apps::App;
use crate::decorators;
use crate::token::Token;
use crate::value::{List, Object, Place, Value};
use crate::values::Values;

/// The fields of `@Module()`, and of the objects that dynamic modules return.
#[derive(Debug)]
pub struct Module {
    pub class: Place,
    pub is_global: bool,
    pub imports: Vec<Import>,
    pub controllers: Vec<Place>,
    pub providers: Vec<Provider>,
    pub exports: Vec<Export>,
    pub unknown: Unknown,
}

/// Which lists may hold more than what was found.
#[derive(Clone, Copy, Debug, Default)]
pub struct Unknown {
    pub imports: bool,
    pub controllers: bool,
    pub providers: bool,
    pub exports: bool,
}

impl Unknown {
    fn any(self) -> bool {
        self.imports || self.controllers || self.providers || self.exports
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Import {
    Own(Place),
    Library { package: String, name: String },
}

impl Import {
    pub fn own(&self) -> Option<&Place> {
        match self {
            Self::Own(class) => Some(class),
            Self::Library { .. } => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Export {
    Token(Token),
    Module(Place),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Provider {
    pub token: Token,
    pub source: Source,
    /// Where the module mentions it.
    pub place: Place,
}

/// How Nest gets the value.
#[derive(Clone, Debug, PartialEq)]
pub enum Source {
    Class(Place),
    LibraryClass(String),
    /// The places of the tokens that the factory asks for.
    Factory(Vec<Place>),
    Existing(Place),
    Value,
    Unknown,
}

pub type Modules = Vec<Module>;

/// Finds every module class, and what it's made of. Apps can start with a dynamic module.
pub fn read(values: &Values<'_>, files: &[PathBuf], apps: &[App]) -> Result<Modules, EngineError> {
    let mut modules = Vec::new();
    let mut extras = HashMap::new();
    for app in apps {
        read_import(
            values,
            &values.of(&app.start)?,
            &mut Vec::new(),
            &mut extras,
        )?;
    }
    for file in files {
        let Some(file) = values.code.file(file)? else {
            continue;
        };
        for class in file.nodes().filter(|node| node.kind() == Kind::Class) {
            let class = Place::new(&file, class);
            if let Some(module) = read_module(values, class, &mut extras)? {
                modules.push(module);
            }
        }
    }
    add_extras(values, &mut modules, extras)?;
    Ok(modules)
}

/// Objects like `{ module: UsersModule, providers }`, by the class of the module.
type Extras = HashMap<Place, Vec<Object>>;

fn read_module(
    values: &Values<'_>,
    class: Place,
    extras: &mut Extras,
) -> Result<Option<Module>, EngineError> {
    let decorators = decorators::of(values, &class)?;
    let Some(decorator) = decorators.find("Module") else {
        return Ok(None);
    };
    let mut module = Module {
        is_global: decorators.find("Global").is_some(),
        imports: Vec::new(),
        controllers: Vec::new(),
        providers: Vec::new(),
        exports: Vec::new(),
        unknown: Unknown::default(),
        class,
    };
    if let Some(fields) = decorator.arguments.first() {
        let value = values.of(fields)?;
        fill(values, &mut module, &value, extras)?;
    }
    Ok(Some(module))
}

/// A dynamic module can import another one, so this goes on until nothing is new.
fn add_extras(
    values: &Values<'_>,
    modules: &mut Modules,
    mut extras: Extras,
) -> Result<(), EngineError> {
    let mut seen = HashSet::new();
    loop {
        let mut next = Extras::new();
        for module in modules.iter_mut() {
            for object in extras.remove(&module.class).unwrap_or_default() {
                if seen.insert((module.class.clone(), object.place.clone())) {
                    fill(values, module, &Value::Object(object), &mut next)?;
                }
            }
        }
        if next.is_empty() {
            return Ok(());
        }
        extras = next;
    }
}

fn fill(
    values: &Values<'_>,
    module: &mut Module,
    fields: &Value,
    extras: &mut Extras,
) -> Result<(), EngineError> {
    let Value::Object(fields) = fields else {
        module.unknown = Unknown {
            imports: true,
            controllers: true,
            providers: true,
            exports: true,
        };
        return Ok(());
    };
    let list = |name: &str| match fields.field(name) {
        Some(field) => values.list(field),
        None => Ok(List {
            items: Vec::new(),
            is_complete: fields.is_complete,
        }),
    };
    if let Some(global) = fields.field("global") {
        module.is_global |= global.node().text() != "false";
    }

    let imports = list("imports")?;
    module.unknown.imports |= !imports.is_complete;
    for item in imports.items {
        for option in values.of(&item)?.options() {
            let is_known = read_import(values, &option, &mut module.imports, extras)?;
            module.unknown.imports |= !is_known;
        }
    }

    let controllers = list("controllers")?;
    module.unknown.controllers |= !controllers.is_complete;
    for item in controllers.items {
        for option in values.of(&item)?.options() {
            match option {
                Value::Class(class) => add(&mut module.controllers, class),
                _ => module.unknown.controllers = true,
            }
        }
    }

    let providers = list("providers")?;
    module.unknown.providers |= !providers.is_complete;
    for item in providers.items {
        for option in values.of(&item)?.options() {
            match read_provider(values, &item, option)? {
                Some(provider) => {
                    module.unknown.providers |= provider.token == Token::Unknown;
                    add(&mut module.providers, provider);
                }
                None => module.unknown.providers = true,
            }
        }
    }

    let exports = list("exports")?;
    module.unknown.exports |= !exports.is_complete;
    for item in exports.items {
        for option in values.of(&item)?.options() {
            match read_export(values, &option, extras)? {
                Some(export) => add(&mut module.exports, export),
                None => module.unknown.exports = true,
            }
        }
    }
    Ok(())
}

fn add<T: PartialEq>(list: &mut Vec<T>, item: T) {
    if !list.contains(&item) {
        list.push(item);
    }
}

/// Returns whether it was understood.
fn read_import(
    values: &Values<'_>,
    value: &Value,
    imports: &mut Vec<Import>,
    extras: &mut Extras,
) -> Result<bool, EngineError> {
    match value {
        Value::Class(class) => add(imports, Import::Own(class.clone())),
        Value::Library { package, name } | Value::Configured { package, name } => {
            let (package, name) = (package.clone(), name.clone());
            add(imports, Import::Library { package, name });
        }
        Value::Object(object) => {
            let Some(module) = object.field("module") else {
                return Ok(false);
            };
            let module = values.of(module)?;
            if let Value::Class(class) = &module {
                extras
                    .entry(class.clone())
                    .or_default()
                    .push(object.clone());
            }
            return read_import(values, &module, imports, extras);
        }
        _ => return Ok(false),
    }
    Ok(true)
}

fn read_provider(
    values: &Values<'_>,
    place: &Place,
    value: Value,
) -> Result<Option<Provider>, EngineError> {
    let (token, source) = match &value {
        Value::Class(class) => (Token::from(&value), Source::Class(class.clone())),
        Value::Library { name, .. } => (Token::from(&value), Source::LibraryClass(name.clone())),
        Value::Object(object) => {
            let Some(token) = object.field("provide") else {
                return Ok(None);
            };
            let token = Token::from(&values.of(token)?);
            (token, read_source(values, object)?)
        }
        _ => return Ok(None),
    };
    // A shared provider is shown where it's written, not where the module names it.
    let place = match value {
        Value::Object(object) => object.place,
        _ => place.clone(),
    };
    Ok(Some(Provider {
        token,
        source,
        place,
    }))
}

fn read_source(values: &Values<'_>, object: &Object) -> Result<Source, EngineError> {
    if let Some(class) = object.field("useClass") {
        return Ok(match values.of(class)? {
            Value::Class(class) => Source::Class(class),
            Value::Library { name, .. } => Source::LibraryClass(name),
            _ => Source::Unknown,
        });
    }
    if object.field("useFactory").is_some() {
        let wanted = match object.field("inject") {
            Some(inject) => values.list(inject)?.items,
            None => Vec::new(),
        };
        return Ok(Source::Factory(wanted));
    }
    if let Some(existing) = object.field("useExisting") {
        return Ok(Source::Existing(existing.clone()));
    }
    let is_value = object.field("useValue").is_some();
    Ok(if is_value {
        Source::Value
    } else {
        Source::Unknown
    })
}

fn read_export(
    values: &Values<'_>,
    value: &Value,
    extras: &mut Extras,
) -> Result<Option<Export>, EngineError> {
    if let Value::Class(class) = value
        && decorators::of(values, class)?.find("Module").is_some()
    {
        return Ok(Some(Export::Module(class.clone())));
    }
    if let Value::Object(object) = value {
        if let Some(token) = object.field("provide") {
            return Ok(Some(Export::Token(Token::from(&values.of(token)?))));
        }
        let mut found = Vec::new();
        read_import(values, value, &mut found, extras)?;
        let own = found.first().and_then(Import::own);
        return Ok(own.map(|class| Export::Module(class.clone())));
    }
    if let Value::Configured { package, name } = value {
        let (package, name) = (package.clone(), name.clone());
        return Ok(Some(Export::Token(Token::Library { package, name })));
    }
    let token = Token::from(value);
    Ok(Some(Export::Token(token)).filter(|export| *export != Export::Token(Token::Unknown)))
}

/// Who asks for each provider, by its module and token.
pub type UsedBy = HashMap<(Place, Token), Vec<NestName>>;

pub fn describe(modules: &Modules, used_by: &UsedBy) -> Vec<NestModule> {
    let names = |classes: &[Place]| classes.iter().map(name).collect::<Vec<_>>();
    let mut described: Vec<_> = modules
        .iter()
        .map(|module| NestModule {
            name: module.class.name(),
            location: module.class.location(),
            is_global: module.is_global,
            imports: module.imports.iter().map(import_name).collect(),
            controllers: names(&module.controllers),
            providers: module
                .providers
                .iter()
                .map(|provider| describe_provider(module, provider, used_by))
                .collect(),
            exports: module.exports.iter().map(export_name).collect(),
            is_partial: module.unknown.any(),
        })
        .collect();
    described.sort_by(|one, other| (&one.name, &one.location).cmp(&(&other.name, &other.location)));
    described
}

fn describe_provider(module: &Module, provider: &Provider, used_by: &UsedBy) -> NestProvider {
    let (implementation, location) = match &provider.source {
        Source::Class(class) => (class.name(), class.location()),
        source => (source.name(), provider.place.location()),
    };
    let is_exported = module.exports.iter().any(|export| match export {
        Export::Token(token) => *token == provider.token && *token != Token::Unknown,
        Export::Module(_) => false,
    });
    let key = (module.class.clone(), provider.token.clone());
    NestProvider {
        token: provider.token_name(),
        implementation,
        location,
        is_exported,
        used_by: used_by.get(&key).cloned().unwrap_or_default(),
    }
}

impl Provider {
    pub fn token_name(&self) -> String {
        if self.token != Token::Unknown {
            return self.token.to_string();
        }
        let mut fields = self.place.node().listed();
        let field = fields.find(|field| field.name().is_some_and(|name| name.text() == "provide"));
        let value = field.and_then(|field| field.after(":"));
        value.map_or_else(|| "…".to_owned(), |value| one_line(&value.text()))
    }
}

impl Source {
    pub fn name(&self) -> String {
        match self {
            Self::Class(class) => class.name(),
            Self::LibraryClass(name) => name.clone(),
            Self::Factory(_) => "useFactory".to_owned(),
            Self::Existing(token) => format!("useExisting {}", one_line(&token.node().text())),
            Self::Value => "useValue".to_owned(),
            Self::Unknown => "…".to_owned(),
        }
    }
}

pub fn name(class: &Place) -> NestName {
    NestName {
        name: class.name(),
        location: Some(class.location()),
    }
}

fn import_name(import: &Import) -> NestName {
    match import {
        Import::Own(class) => name(class),
        Import::Library { name, .. } => NestName {
            name: name.clone(),
            location: None,
        },
    }
}

fn export_name(export: &Export) -> String {
    match export {
        Export::Token(token) => token.to_string(),
        Export::Module(class) => class.name(),
    }
}

/// Code in one short line.
pub fn one_line(text: &str) -> String {
    const LONGEST: usize = 40;
    let words: Vec<_> = text.split_whitespace().collect();
    let line = words.join(" ");
    if line.chars().count() <= LONGEST {
        return line;
    }
    let start: String = line.chars().take(LONGEST - 1).collect();
    start + "…"
}
