use std::fmt;

use crate::value::{Place, Value};

/// What providers are asked for by.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Token {
    Class(Place),
    Library {
        package: String,
        name: String,
    },
    Text(String),
    /// A constant that only equals itself, such as a symbol.
    Named(Place),
    Unknown,
}

impl From<&Value> for Token {
    fn from(value: &Value) -> Self {
        match value {
            Value::Class(class) => Self::Class(class.clone()),
            Value::Library { package, name } => Self::Library {
                package: package.clone(),
                name: name.clone(),
            },
            Value::Text(text) if !text.contains('…') => Self::Text(text.clone()),
            Value::Named(place) => Self::Named(place.clone()),
            _ => Self::Unknown,
        }
    }
}

impl fmt::Display for Token {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Class(place) | Self::Named(place) => formatter.write_str(&place.name()),
            Self::Library { name, .. } => formatter.write_str(name),
            Self::Text(text) => formatter.write_str(text),
            Self::Unknown => formatter.write_str("…"),
        }
    }
}
