//! Finds what a name in the code belongs to.

use knockon_engine::{EngineError, Kind, Node};

use crate::code::{Code, Target};
use crate::value::Place;

pub enum Meaning {
    /// A class, function, variable or enum.
    Declared(Place),
    /// A whole file, from `import * as`.
    File(Place),
    Library {
        package: String,
        name: String,
    },
    /// A parameter, or a name that isn't declared anywhere here.
    Unknown,
}

pub fn look_up(code: &Code<'_>, from: &Place, name: &str) -> Result<Meaning, EngineError> {
    let mut around = Some(from.node());
    while let Some(node) = around {
        if is_parameter(node, name) {
            return Ok(Meaning::Unknown);
        }
        if [Kind::Block, Kind::File].contains(&node.kind())
            && let Some(found) = declared_in(node, name)
        {
            return Ok(Meaning::Declared(from.with(found)));
        }
        around = node.parent();
    }
    let Some(import) = from.file.imports.get(name) else {
        return Ok(Meaning::Unknown);
    };
    Ok(match code.target(&from.file, import)? {
        Target::Library { package, .. } if import.name == "*" => Meaning::Library {
            package,
            name: "*".to_owned(),
        },
        Target::Library { package, name } => Meaning::Library { package, name },
        Target::Own(file, node) => match Place::at(&file, node) {
            Some(place) if place.node().kind() == Kind::File => Meaning::File(place),
            Some(place) => Meaning::Declared(place),
            None => Meaning::Unknown,
        },
    })
}

/// Finds a declaration directly in a file or block.
pub fn declared_in<'a>(node: Node<'a>, name: &str) -> Option<Node<'a>> {
    let has_name = |node: &Node<'_>| node.name().is_some_and(|found| found.text() == name);
    node.listed().find_map(|statement| match statement.kind() {
        Kind::Class | Kind::Function | Kind::Enum => Some(statement).filter(has_name),
        Kind::VariableStatement => {
            let variables = statement.part(Kind::Variables)?;
            variables.listed().find(has_name)
        }
        _ => None,
    })
}

fn is_parameter(node: Node<'_>, name: &str) -> bool {
    let kinds = [Kind::Function, Kind::Method, Kind::Constructor];
    let mut parameters = node.listed().filter(|part| part.kind() == Kind::Parameter);
    kinds.contains(&node.kind())
        && parameters.any(|parameter| parameter.name().is_some_and(|found| found.text() == name))
}
