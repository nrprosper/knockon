//! Works out what expressions are, without running them.

use std::cell::RefCell;
use std::collections::HashMap;
use std::iter;

use knockon_engine::{EngineError, Kind, Node};

use crate::code::{Code, unquote};
use crate::names::{Meaning, declared_in, look_up};
use crate::value::{List, Object, Place, Value};

/// Enough for real code, and it ends code that calls itself.
const MAX_DEPTH: usize = 40;

pub struct Values<'a> {
    pub code: Code<'a>,
    known: RefCell<HashMap<Place, Value>>,
    depth: RefCell<usize>,
}

type Found<T> = Result<T, EngineError>;

impl<'a> Values<'a> {
    pub fn new(code: Code<'a>) -> Self {
        Self {
            code,
            known: RefCell::default(),
            depth: RefCell::new(0),
        }
    }

    pub fn of(&self, place: &Place) -> Found<Value> {
        if let Some(value) = self.known.borrow().get(place) {
            return Ok(value.clone());
        }
        if *self.depth.borrow() >= MAX_DEPTH {
            return Ok(Value::Unknown);
        }
        // Code that leads back to itself finds this.
        let known = self
            .known
            .borrow_mut()
            .insert(place.clone(), Value::Unknown);
        debug_assert!(known.is_none());
        *self.depth.borrow_mut() += 1;
        let value = self.read(place);
        *self.depth.borrow_mut() -= 1;
        let value = value?;
        self.known.borrow_mut().insert(place.clone(), value.clone());
        Ok(value)
    }

    fn read(&self, place: &Place) -> Found<Value> {
        let node = place.node();
        let first = || node.parts().next().map(|part| place.with(part));
        Ok(match node.kind() {
            Kind::Text => Value::Text(unquote(&node.text())),
            Kind::Number => Value::Text(node.text()),
            Kind::Template => Value::Text(self.template(place)?),
            Kind::Array => Value::List(self.array(place)?),
            Kind::Object => Value::Object(self.object(place)?),
            Kind::Function => Value::Function(place.clone()),
            Kind::Class => Value::Class(place.clone()),
            Kind::Variable => self.variable(place)?,
            Kind::Name => self.name(place, &node.text())?,
            Kind::Member | Kind::QualifiedName => self.member(place)?,
            Kind::Element => self.element(place)?,
            Kind::Call => self.call(place)?,
            Kind::New => match first() {
                Some(class) => Value::Instance(Box::new(self.of(&class)?)),
                None => Value::Unknown,
            },
            Kind::Brackets
            | Kind::As
            | Kind::NotNull
            | Kind::Satisfies
            | Kind::Await
            | Kind::TypeName => match first() {
                Some(inner) => self.of(&inner)?,
                None => Value::Unknown,
            },
            Kind::TypeCast => match node.parts().last() {
                Some(inner) => self.of(&place.with(inner))?,
                None => Value::Unknown,
            },
            Kind::Conditional => {
                let parts: Vec<_> = node.parts().collect();
                match parts.as_slice() {
                    [_, _, yes, _, no, ..] => {
                        self.either([self.of(&place.with(*yes))?, self.of(&place.with(*no))?])
                    }
                    _ => Value::Unknown,
                }
            }
            Kind::Binary => self.binary(place)?,
            Kind::Other if ["null", "false"].contains(&node.text().as_str()) => Value::Nothing,
            _ => Value::Unknown,
        })
    }

    fn either(&self, values: impl IntoIterator<Item = Value>) -> Value {
        let mut all: Vec<Value> = Vec::new();
        for value in values {
            let values = match value {
                Value::Either(values) => values,
                value => vec![value],
            };
            for value in values {
                if !all.contains(&value) {
                    all.push(value);
                }
            }
        }
        match all.len() {
            0 => Value::Unknown,
            1 => all.remove(0),
            _ => Value::Either(all),
        }
    }

    fn name(&self, place: &Place, name: &str) -> Found<Value> {
        Ok(match look_up(&self.code, place, name)? {
            Meaning::Declared(found) => self.of(&found)?,
            Meaning::Library { package, name } => Value::Library { package, name },
            Meaning::Unknown if name == "undefined" => Value::Nothing,
            Meaning::Unknown | Meaning::File(_) => Value::Unknown,
        })
    }

    fn variable(&self, place: &Place) -> Found<Value> {
        let node = place.node();
        let Some(value) = node.after("=") else {
            return Ok(Value::Unknown);
        };
        let is_constant = node
            .parent()
            .is_some_and(|variables| variables.text().contains("const "));
        Ok(match self.of(&place.with(value))? {
            Value::List(mut list) => {
                list.add(self.added_later(place)?);
                list.is_complete &= is_constant;
                Value::List(list)
            }
            _ if !is_constant => Value::Unknown,
            Value::Unknown | Value::Instance(_) => Value::Named(place.clone()),
            value => value,
        })
    }

    /// What `push` and the like add to a list in the same file.
    fn added_later(&self, variable: &Place) -> Found<List> {
        let name = variable.name();
        let mut added = List::EMPTY;
        for call in variable.file.nodes() {
            if call.kind() != Kind::Call {
                continue;
            }
            let Some(callee) = call.part(Kind::Member) else {
                continue;
            };
            let parts: Vec<_> = callee.parts().collect();
            let [list, .., method] = parts.as_slice() else {
                continue;
            };
            if list.text() != name || !["push", "unshift"].contains(&method.text().as_str()) {
                continue;
            }
            let from = variable.with(*list);
            let is_same = matches!(look_up(&self.code, &from, &name)?, Meaning::Declared(found) if found == *variable);
            if is_same {
                for item in call.arguments() {
                    added.add(self.item(&variable.with(item))?);
                }
            }
        }
        Ok(added)
    }

    fn array(&self, place: &Place) -> Found<List> {
        let mut list = List::EMPTY;
        for item in place.node().listed() {
            list.add(self.item(&place.with(item))?);
        }
        Ok(list)
    }

    /// One item, or all items of a list that is spread out.
    pub fn item(&self, place: &Place) -> Found<List> {
        let node = place.node();
        if node.kind() != Kind::Spread {
            return Ok(List {
                items: vec![place.clone()],
                is_complete: true,
            });
        }
        match node.parts().next() {
            Some(inner) => self.list(&place.with(inner)),
            None => Ok(List::EMPTY),
        }
    }

    /// Reads an expression as a list. Conditions give everything that may be in it.
    pub fn list(&self, place: &Place) -> Found<List> {
        Ok(self.as_list(self.of(place)?))
    }

    fn as_list(&self, value: Value) -> List {
        match value {
            Value::Nothing => List::EMPTY,
            Value::List(list) => list,
            Value::Either(values) => {
                let mut all = List::EMPTY;
                for value in values {
                    all.add(self.as_list(value));
                }
                all
            }
            _ => List {
                items: Vec::new(),
                is_complete: false,
            },
        }
    }

    fn object(&self, place: &Place) -> Found<Object> {
        let mut object = Object {
            place: place.clone(),
            fields: Vec::new(),
            is_complete: true,
        };
        for member in place.node().listed() {
            let name = member.name();
            let known = name.filter(|name| name.kind() != Kind::ComputedName);
            let name = known.map(|name| match name.kind() {
                Kind::Text => unquote(&name.text()),
                _ => name.text(),
            });
            let value = match member.kind() {
                Kind::Assignment => member.after(":"),
                Kind::Shorthand => member.name(),
                Kind::Method => Some(member),
                Kind::SpreadMember => {
                    self.spread_object(&place.with(member), &mut object)?;
                    continue;
                }
                _ => None,
            };
            match (name, value) {
                (Some(name), Some(value)) => object.fields.push((name, place.with(value))),
                _ => object.is_complete = false,
            }
        }
        Ok(object)
    }

    fn spread_object(&self, member: &Place, object: &mut Object) -> Found<()> {
        let inner = member.node().parts().next();
        let value = match inner {
            Some(inner) => self.of(&member.with(inner))?,
            None => Value::Unknown,
        };
        match value {
            Value::Nothing => {}
            Value::Object(other) => {
                object.fields.extend(other.fields);
                object.is_complete &= other.is_complete;
            }
            _ => object.is_complete = false,
        }
        Ok(())
    }

    fn member(&self, place: &Place) -> Found<Value> {
        let parts: Vec<_> = place.node().parts().collect();
        let [owner, .., name] = parts.as_slice() else {
            return Ok(Value::Unknown);
        };
        self.field_of(&place.with(*owner), &name.text())
    }

    fn element(&self, place: &Place) -> Found<Value> {
        let parts: Vec<_> = place.node().parts().collect();
        let [owner, .., key] = parts.as_slice() else {
            return Ok(Value::Unknown);
        };
        match self.of(&place.with(*key))? {
            Value::Text(key) => self.field_of(&place.with(*owner), &key),
            _ => Ok(Value::Unknown),
        }
    }

    fn field_of(&self, owner: &Place, name: &str) -> Found<Value> {
        let node = owner.node();
        if node.kind() == Kind::Name {
            match look_up(&self.code, owner, &node.text())? {
                Meaning::File(file) => {
                    let found = declared_in(file.node(), name).map(|found| file.with(found));
                    return found.map_or(Ok(Value::Unknown), |found| self.of(&found));
                }
                Meaning::Declared(found) if found.node().kind() == Kind::Enum => {
                    return self.enum_member(&found, name);
                }
                Meaning::Library { package, name: all } if all == "*" => {
                    let name = name.to_owned();
                    return Ok(Value::Library { package, name });
                }
                _ => {}
            }
        }
        match self.of(owner)? {
            Value::Object(object) => match object.field(name) {
                Some(field) => self.of(field),
                None => Ok(Value::Unknown),
            },
            Value::Class(class) if name == "name" => Ok(Value::Text(class.name())),
            Value::Class(class) => match self.fixed_member(&class, name)? {
                Some(member) => self.fixed_value(&member),
                None => Ok(Value::Unknown),
            },
            _ => Ok(Value::Unknown),
        }
    }

    fn enum_member(&self, place: &Place, name: &str) -> Found<Value> {
        let has_name = |member: &Node<'_>| {
            let found = member.name().map(Node::text).unwrap_or_default();
            found.trim_matches(['\'', '"']) == name
        };
        let Some(member) = place.node().listed().find(has_name) else {
            return Ok(Value::Unknown);
        };
        match member.after("=") {
            Some(value) => self.of(&place.with(value)),
            None => Ok(Value::Named(place.with(member))),
        }
    }

    /// A static member, also from the classes it extends.
    fn fixed_member(&self, class: &Place, name: &str) -> Found<Option<Place>> {
        let mut class = Some(class.clone());
        for _ in 0..MAX_DEPTH {
            let Some(current) = class else { break };
            let found = current.node().listed().find(|member| {
                member.name().is_some_and(|found| found.text() == name)
                    && member.listed().any(|part| part.kind() == Kind::Static)
            });
            if let Some(found) = found {
                return Ok(Some(current.with(found)));
            }
            class = self.base_of(&current)?;
        }
        Ok(None)
    }

    fn fixed_value(&self, member: &Place) -> Found<Value> {
        match member.node().kind() {
            Kind::Method => Ok(Value::Function(member.clone())),
            _ => match member.node().after("=") {
                Some(value) => self.of(&member.with(value)),
                None => Ok(Value::Unknown),
            },
        }
    }

    /// The class of this project that another one extends.
    pub fn base_of(&self, class: &Place) -> Found<Option<Place>> {
        let mut clauses = class.node().listed();
        let clause =
            clauses.find(|part| part.kind() == Kind::Extends && part.text().starts_with("extends"));
        let base = clause.and_then(|clause| clause.listed().next()?.parts().next());
        let Some(base) = base else {
            return Ok(None);
        };
        Ok(match self.of(&class.with(base))? {
            Value::Class(base) if base != *class => Some(base),
            _ => None,
        })
    }

    fn call(&self, place: &Place) -> Found<Value> {
        let node = place.node();
        let Some(callee) = node.parts().next() else {
            return Ok(Value::Unknown);
        };
        let arguments = node.arguments();
        if callee.kind() == Kind::Member {
            let parts: Vec<_> = callee.parts().collect();
            if let [owner, .., method] = parts.as_slice()
                && let Some(value) =
                    self.list_method(&place.with(*owner), &method.text(), place, &arguments)?
            {
                return Ok(value);
            }
        }
        match self.of(&place.with(callee))? {
            Value::Function(function) => self.result_of(&function),
            Value::Library { package, name }
                if package == "@nestjs/common" && name == "forwardRef" =>
            {
                match arguments.first() {
                    Some(argument) => match self.of(&place.with(*argument))? {
                        Value::Function(function) => self.result_of(&function),
                        _ => Ok(Value::Unknown),
                    },
                    None => Ok(Value::Unknown),
                }
            }
            _ if callee.kind() == Kind::Member => self.library_module(&place.with(callee)),
            _ => Ok(Value::Unknown),
        }
    }

    /// `ConfigModule.forRoot()` still says which module it is.
    fn library_module(&self, callee: &Place) -> Found<Value> {
        let Some(owner) = callee.node().parts().next() else {
            return Ok(Value::Unknown);
        };
        Ok(match self.of(&callee.with(owner))? {
            Value::Library { package, name } => Value::Configured { package, name },
            _ => Value::Unknown,
        })
    }

    fn list_method(
        &self,
        owner: &Place,
        method: &str,
        call: &Place,
        arguments: &[Node<'_>],
    ) -> Found<Option<Value>> {
        if owner.node().text() == "Object" && method == "values" {
            let Some(argument) = arguments.first() else {
                return Ok(None);
            };
            return Ok(match self.of(&call.with(*argument))? {
                Value::Object(object) => Some(Value::List(List {
                    is_complete: object.is_complete,
                    items: object.fields.into_iter().map(|(_, field)| field).collect(),
                })),
                _ => None,
            });
        }
        if !["concat", "filter", "flat", "reverse", "slice", "sort"].contains(&method) {
            return Ok(None);
        }
        let value = self.of(owner)?;
        if !matches!(value, Value::List(_) | Value::Either(_)) {
            return Ok(None);
        }
        let mut list = self.as_list(value);
        if method == "concat" {
            for argument in arguments {
                list.add(self.list(&call.with(*argument))?);
            }
        }
        Ok(Some(Value::List(list)))
    }

    /// Everything that a function may return.
    pub fn result_of(&self, function: &Place) -> Found<Value> {
        let results = self.results(function);
        let values: Found<Vec<_>> = results.iter().map(|result| self.of(result)).collect();
        Ok(self.either(values?))
    }

    /// The expressions that a function returns.
    pub fn results(&self, function: &Place) -> Vec<Place> {
        let node = function.node();
        let Some(body) = node.part(Kind::Block) else {
            let body = node.after("=>").map(|body| function.with(body));
            return body.into_iter().collect();
        };
        let kinds = [
            Kind::Function,
            Kind::Method,
            Kind::Getter,
            Kind::Constructor,
        ];
        let is_its_own = |found: &Node<'_>| {
            let mut around = iter::successors(found.parent(), |around| around.parent());
            let nearest = around.find(|around| kinds.contains(&around.kind()));
            nearest.is_some_and(|nearest| nearest.index() == node.index())
        };
        let returns = body.within().filter(|found| found.kind() == Kind::Return);
        let values = returns.filter(is_its_own);
        let values = values.filter_map(|found| found.parts().next());
        values.map(|value| function.with(value)).collect()
    }

    /// The expression that a constant was made with.
    pub fn origin_of(&self, name: &Place) -> Found<Option<Place>> {
        let node = name.node();
        if node.kind() != Kind::Name {
            return Ok(None);
        }
        let Meaning::Declared(found) = look_up(&self.code, name, &node.text())? else {
            return Ok(None);
        };
        let value = found.node().after("=");
        let is_variable = found.node().kind() == Kind::Variable;
        Ok(value.filter(|_| is_variable).map(|value| found.with(value)))
    }

    fn template(&self, place: &Place) -> Found<String> {
        let mut text = String::new();
        for part in place.node().parts() {
            if part.kind() == Kind::TemplateStart {
                text += inside(&part.text());
            }
        }
        for part in place.node().listed() {
            let mut parts = part.parts();
            let value = parts.next();
            text += &match value {
                Some(value) => as_text(&self.of(&place.with(value))?),
                None => "…".to_owned(),
            };
            text += parts.next().map(Node::text).as_deref().map_or("", inside);
        }
        Ok(text)
    }

    fn binary(&self, place: &Place) -> Found<Value> {
        let parts: Vec<_> = place.node().parts().collect();
        let [left, mark, right] = parts.as_slice() else {
            return Ok(Value::Unknown);
        };
        let (left, right) = (place.with(*left), place.with(*right));
        Ok(match mark.kind() {
            Kind::Plus => match (self.of(&left)?, self.of(&right)?) {
                (left, right) if is_text(&left) || is_text(&right) => {
                    Value::Text(as_text(&left) + &as_text(&right))
                }
                _ => Value::Unknown,
            },
            Kind::And => self.either([Value::Nothing, self.of(&right)?]),
            Kind::Or | Kind::IfNull => self.either([self.of(&left)?, self.of(&right)?]),
            _ => Value::Unknown,
        })
    }
}

fn is_text(value: &Value) -> bool {
    matches!(value, Value::Text(_))
}

pub fn as_text(value: &Value) -> String {
    match value {
        Value::Text(text) => text.clone(),
        _ => "…".to_owned(),
    }
}

// Takes the marks off `x${`, }y${ and }z`.
fn inside(text: &str) -> &str {
    let text = text.strip_prefix(['`', '}']).unwrap_or(text);
    text.strip_suffix("${")
        .or_else(|| text.strip_suffix('`'))
        .unwrap_or(text)
}
