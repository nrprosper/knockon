use std::hash::{Hash, Hasher};
use std::rc::Rc;

use knockon_engine::Node;
use knockon_protocol::Location;

use crate::code::File;

/// Some piece of code. Two places are equal when they are the same piece.
#[derive(Clone, Debug)]
pub struct Place {
    pub file: Rc<File>,
    node: usize,
}

impl Place {
    pub fn new(file: &Rc<File>, node: Node<'_>) -> Self {
        Self::at(file, node.index()).expect("a node is in its own file")
    }

    pub fn at(file: &Rc<File>, node: usize) -> Option<Self> {
        file.node(node)?;
        Some(Self {
            file: Rc::clone(file),
            node,
        })
    }

    pub fn node(&self) -> Node<'_> {
        self.file.node(self.node).expect("checked when it was made")
    }

    /// Another piece of the same file.
    pub fn with(&self, node: Node<'_>) -> Self {
        Self::new(&self.file, node)
    }

    /// What it declares, or an empty text.
    pub fn name(&self) -> String {
        self.node().name().map(Node::text).unwrap_or_default()
    }

    /// Where its name is, or where it starts.
    pub fn location(&self) -> Location {
        let node = self.node();
        self.file.location(node.name().unwrap_or(node))
    }
}

impl PartialEq for Place {
    fn eq(&self, other: &Self) -> bool {
        self.node == other.node && self.file.path == other.file.path
    }
}

impl Eq for Place {}

impl Hash for Place {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.file.path.hash(state);
        self.node.hash(state);
    }
}

/// What an expression is, as far as reading the code can tell.
#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    /// `undefined`, `null` and `false`.
    Nothing,
    /// Unknown parts are written as `…`.
    Text(String),
    List(List),
    Object(Object),
    Class(Place),
    /// `new Something()`.
    Instance(Box<Value>),
    Function(Place),
    /// Something with a name of its own, such as `const A = Symbol()`.
    Named(Place),
    Library {
        package: String,
        name: String,
    },
    /// A module of a library with options, such as `ConfigModule.forRoot()`.
    Configured {
        package: String,
        name: String,
    },
    /// Either one, depending on a condition.
    Either(Vec<Value>),
    Unknown,
}

/// Everything that may be in a list. What is inside is read when it's needed.
#[derive(Clone, Debug, PartialEq)]
pub struct List {
    pub items: Vec<Place>,
    /// Whether nothing else can be in it.
    pub is_complete: bool,
}

impl List {
    pub const EMPTY: Self = Self {
        items: Vec::new(),
        is_complete: true,
    };

    pub fn add(&mut self, other: Self) {
        self.items.extend(other.items);
        self.is_complete &= other.is_complete;
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Object {
    pub place: Place,
    /// Later fields win.
    pub fields: Vec<(String, Place)>,
    pub is_complete: bool,
}

impl Value {
    /// Each thing that it may be.
    pub fn options(self) -> Vec<Self> {
        match self {
            Self::Nothing => Vec::new(),
            Self::Either(values) => values.into_iter().flat_map(Self::options).collect(),
            value => vec![value],
        }
    }
}

impl Object {
    pub fn field(&self, name: &str) -> Option<&Place> {
        let mut fields = self.fields.iter().rev();
        fields
            .find(|(field, _)| field == name)
            .map(|(_, place)| place)
    }
}
