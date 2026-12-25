use knockon_engine::{EngineError, Kind};

use crate::value::{Place, Value};
use crate::values::Values;

/// A decorator of a library, also when it comes from a decorator of the project.
#[derive(Clone, Debug)]
pub struct Decorator {
    pub package: String,
    pub name: String,
    pub arguments: Vec<Place>,
}

impl Decorator {
    pub fn is(&self, package: &str, name: &str) -> bool {
        self.package == package && self.name == name
    }

    pub fn is_nest(&self, name: &str) -> bool {
        self.is("@nestjs/common", name)
    }
}

#[derive(Debug, Default)]
pub struct Decorators {
    pub all: Vec<Decorator>,
    /// Whether every one of them was understood.
    pub is_complete: bool,
}

impl Decorators {
    pub fn find(&self, name: &str) -> Option<&Decorator> {
        self.all.iter().find(|decorator| decorator.is_nest(name))
    }
}

/// Reads the decorators of a class, a member or a parameter.
pub fn of(values: &Values<'_>, place: &Place) -> Result<Decorators, EngineError> {
    let mut found = Decorators {
        all: Vec::new(),
        is_complete: true,
    };
    for part in place.node().listed() {
        if part.kind() == Kind::Decorator
            && let Some(expression) = part.parts().next()
        {
            read(values, &place.with(expression), &mut found, 0)?;
        }
    }
    Ok(found)
}

fn read(
    values: &Values<'_>,
    place: &Place,
    found: &mut Decorators,
    depth: usize,
) -> Result<(), EngineError> {
    let node = place.node();
    if depth > 8 {
        found.is_complete = false;
        return Ok(());
    }
    if node.kind() != Kind::Call {
        // A name such as `const Admin = SetMetadata('role', 'admin')`.
        return match values.origin_of(place)? {
            Some(origin) if origin.node().kind() == Kind::Call => {
                read(values, &origin, found, depth + 1)
            }
            _ => {
                found.is_complete = false;
                Ok(())
            }
        };
    }
    let Some(callee) = node.parts().next() else {
        return Ok(());
    };
    match values.of(&place.with(callee))? {
        Value::Library { package, name } => {
            let arguments = node.arguments().into_iter();
            let arguments = arguments.map(|argument| place.with(argument));
            if package == "@nestjs/common" && name == "applyDecorators" {
                for argument in arguments {
                    let list = values.item(&argument)?;
                    found.is_complete &= list.is_complete;
                    for item in list.items {
                        read(values, &item, found, depth + 1)?;
                    }
                }
                return Ok(());
            }
            found.all.push(Decorator {
                package,
                name,
                arguments: arguments.collect(),
            });
        }
        Value::Function(function) => {
            let results = values.results(&function);
            found.is_complete &= !results.is_empty();
            for result in results {
                read(values, &result, found, depth + 1)?;
            }
        }
        _ => found.is_complete = false,
    }
    Ok(())
}
