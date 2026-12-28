//! Finds what classes and factories ask for when Nest creates them.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use knockon_engine::{EngineError, Kind, Node};

use crate::decorators::{self, Decorators};
use crate::modules::{Module, Provider, Source};
use crate::token::Token;
use crate::value::{Place, Value};
use crate::values::Values;

/// Something that a class or factory can't do without.
#[derive(Clone, Debug)]
pub struct Want {
    pub token: Token,
    /// The parameter or property that asks for it.
    pub place: Place,
}

/// Nest creates these while it starts a module.
#[derive(Debug)]
pub struct Created {
    pub name: String,
    pub place: Place,
    pub wants: Rc<Vec<Want>>,
}

#[derive(Default)]
pub struct Wants {
    known: RefCell<HashMap<Place, Rc<Vec<Want>>>>,
}

type Found<T> = Result<T, EngineError>;

impl Wants {
    pub fn of_module(&self, values: &Values<'_>, module: &Module) -> Found<Vec<Created>> {
        let mut classes = module.controllers.clone();
        let mut created = Vec::new();
        for provider in &module.providers {
            match &provider.source {
                Source::Class(class) => classes.push(class.clone()),
                source => created.extend(from_source(values, provider, source)?),
            }
        }
        for class in classes.clone() {
            classes.extend(helpers_of(values, &class)?);
        }
        for (index, class) in classes.iter().enumerate() {
            if !classes[..index].contains(class) {
                created.push(Created {
                    name: class.name(),
                    place: class.clone(),
                    wants: self.of_class(values, class)?,
                });
            }
        }
        Ok(created)
    }

    fn of_class(&self, values: &Values<'_>, class: &Place) -> Found<Rc<Vec<Want>>> {
        if let Some(known) = self.known.borrow().get(class) {
            return Ok(Rc::clone(known));
        }
        let wants = Rc::new(read_class(values, class)?);
        let mut known = self.known.borrow_mut();
        Ok(Rc::clone(known.entry(class.clone()).or_insert(wants)))
    }
}

fn from_source(
    values: &Values<'_>,
    provider: &Provider,
    source: &Source,
) -> Found<Option<Created>> {
    let mut wants = Vec::new();
    match source {
        Source::Factory(wanted) => {
            for place in wanted {
                wants.extend(from_factory(values, place)?);
            }
        }
        Source::Existing(place) => wants.push(Want {
            token: Token::from(&values.of(place)?),
            place: place.clone(),
        }),
        _ => return Ok(None),
    }
    Ok(Some(Created {
        name: provider.token_name(),
        place: provider.place.clone(),
        wants: Rc::new(wants),
    }))
}

/// `inject` holds tokens, and `{ token, optional }`.
fn from_factory(values: &Values<'_>, place: &Place) -> Found<Option<Want>> {
    let value = values.of(place)?;
    let token = match &value {
        Value::Object(object) => {
            let is_optional = object.field("optional");
            if is_optional.is_some_and(|optional| optional.node().text() != "false") {
                return Ok(None);
            }
            match object.field("token") {
                Some(token) => Token::from(&values.of(token)?),
                None => Token::Unknown,
            }
        }
        value => Token::from(value),
    };
    let place = place.clone();
    Ok(Some(Want { token, place }))
}

/// Guards and the like that a class names in its decorators.
fn helpers_of(values: &Values<'_>, class: &Place) -> Found<Vec<Place>> {
    const HELPERS: [&str; 4] = ["UseGuards", "UseInterceptors", "UsePipes", "UseFilters"];
    let mut found = Vec::new();
    let methods = class
        .node()
        .listed()
        .filter(|member| member.kind() == Kind::Method);
    let places = methods.map(|method| class.with(method));
    for place in std::iter::once(class.clone()).chain(places) {
        for decorator in decorators::of(values, &place)?.all {
            if decorator.package != "@nestjs/common" || !HELPERS.contains(&decorator.name.as_str())
            {
                continue;
            }
            for argument in &decorator.arguments {
                if let Value::Class(helper) = values.of(argument)? {
                    found.push(helper);
                }
            }
        }
    }
    Ok(found)
}

fn read_class(values: &Values<'_>, class: &Place) -> Found<Vec<Want>> {
    let mut wants = Vec::new();
    let mut current = Some(class.clone());
    let mut has_constructor = false;
    let mut seen = Vec::new();
    while let Some(class) = current.filter(|class| !seen.contains(class)) {
        for member in class.node().listed() {
            let member = class.with(member);
            match member.node().kind() {
                Kind::Property => wants.extend(from_property(values, &member)?),
                Kind::Constructor
                    if !has_constructor && member.node().part(Kind::Block).is_some() =>
                {
                    has_constructor = true;
                    let parameters = member.node().listed();
                    for parameter in parameters.filter(|part| part.kind() == Kind::Parameter) {
                        wants.extend(from_parameter(values, &member.with(parameter))?);
                    }
                }
                _ => {}
            }
        }
        current = values.base_of(&class)?;
        seen.push(class);
    }
    Ok(wants)
}

fn from_property(values: &Values<'_>, place: &Place) -> Found<Option<Want>> {
    let has_decorator = |node: Node<'_>| node.listed().any(|part| part.kind() == Kind::Decorator);
    if !has_decorator(place.node()) {
        return Ok(None);
    }
    let decorators = decorators::of(values, place)?;
    if decorators.find("Inject").is_none() {
        return Ok(None);
    }
    read_want(values, place, &decorators)
}

fn from_parameter(values: &Values<'_>, place: &Place) -> Found<Option<Want>> {
    read_want(values, place, &decorators::of(values, place)?)
}

fn read_want(values: &Values<'_>, place: &Place, decorators: &Decorators) -> Found<Option<Want>> {
    if decorators.find("Optional").is_some() {
        return Ok(None);
    }
    let inject = decorators.find("Inject");
    let token = match inject.and_then(|inject| inject.arguments.first()) {
        Some(token) => Token::from(&values.of(token)?),
        // Decorators of other libraries, such as `@InjectRepository()`, make up a token.
        None if inject.is_none() && (!decorators.all.is_empty() || !decorators.is_complete) => {
            Token::Unknown
        }
        None => match place.node().part(Kind::TypeName) {
            Some(name) => Token::from(&values.of(&place.with(name))?),
            None => Token::Unknown,
        },
    };
    let place = place.clone();
    Ok(Some(Want { token, place }))
}
