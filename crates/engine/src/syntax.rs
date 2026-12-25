use std::iter;
use std::ops::Range;

/// The parts of TypeScript that something here looks at.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// Things in a row, such as arguments, statements or decorators.
    List,
    File,
    Name,
    Text,
    Number,
    Template,
    TemplateStart,
    TemplatePart,
    TemplateRest,
    QualifiedName,
    ComputedName,
    Parameter,
    Decorator,
    Property,
    PropertySignature,
    Method,
    MethodSignature,
    Constructor,
    Getter,
    TypeName,
    Array,
    Object,
    Member,
    Element,
    Call,
    New,
    Super,
    TypeCast,
    Brackets,
    Function,
    Conditional,
    Binary,
    Spread,
    Class,
    BaseType,
    As,
    NotNull,
    Satisfies,
    Await,
    Block,
    Return,
    Variable,
    Variables,
    VariableStatement,
    Enum,
    EnumMember,
    Import,
    ImportStar,
    ImportClause,
    ImportName,
    Export,
    ExportName,
    Extends,
    Assignment,
    Shorthand,
    SpreadMember,
    Static,
    Or,
    IfNull,
    And,
    Plus,
    Question,
    Other,
}

/// One node as the engine sends it. Outer nodes come before inner ones.
#[derive(Clone, Copy, Debug)]
pub struct RawNode {
    pub kind: Kind,
    pub start: u32,
    pub end: u32,
    pub parent: u32,
}

/// The syntax tree of one file, with its text.
#[derive(Debug)]
pub struct Syntax {
    units: Vec<u16>,
    lines: Vec<u32>,
    nodes: Vec<RawNode>,
    /// The number after the last node inside each one.
    ends: Vec<u32>,
}

impl Syntax {
    pub(crate) fn new(text: &str, nodes: Vec<RawNode>) -> Self {
        let units: Vec<_> = text.encode_utf16().collect();
        let breaks = (1..)
            .zip(&units)
            .filter(|(_, unit)| **unit == u16::from(b'\n'));
        let lines = iter::once(0).chain(breaks.map(|(at, _)| at)).collect();
        let mut ends: Vec<_> = (1..).take(nodes.len()).collect();
        for index in (1..nodes.len()).rev() {
            let parent = nodes[index].parent as usize;
            if parent < index {
                ends[parent] = ends[parent].max(ends[index]);
            }
        }
        Self {
            units,
            lines,
            nodes,
            ends,
        }
    }

    pub fn root(&self) -> Option<Node<'_>> {
        // The first node is only a placeholder.
        self.node(1)
    }

    pub fn text(&self) -> String {
        String::from_utf16_lossy(&self.units)
    }

    /// The smallest node at a line and column, both from 1.
    pub fn at(&self, line: u32, column: u32) -> Option<Node<'_>> {
        let line = self.lines.get(line.checked_sub(1)? as usize)?;
        let offset = line + column.checked_sub(1)?;
        let holds =
            |node: &RawNode| node.kind != Kind::List && (node.start..node.end).contains(&offset);
        self.node(self.nodes.iter().rposition(holds)?)
    }

    /// The same number names the same node each time the text is read.
    pub fn node(&self, index: usize) -> Option<Node<'_>> {
        (index < self.nodes.len()).then_some(Node {
            syntax: self,
            index,
        })
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Node<'a> {
    syntax: &'a Syntax,
    index: usize,
}

impl<'a> Node<'a> {
    pub fn index(self) -> usize {
        self.index
    }

    pub fn kind(self) -> Kind {
        self.raw().kind
    }

    /// What holds this node. Lists are left out.
    pub fn parent(self) -> Option<Self> {
        let up = |node: &Self| {
            let parent = node.raw().parent as usize;
            node.syntax
                .node(parent)
                .filter(|_| (1..node.index).contains(&parent))
        };
        iter::successors(up(&self), up).find(|node| node.kind() != Kind::List)
    }

    /// What it is made of, one level down. Lists count as one part.
    pub fn parts(self) -> impl Iterator<Item = Self> + use<'a> {
        let end = self.syntax.ends[self.index] as usize;
        let after = |node: &Self| {
            let next = node.syntax.ends[node.index] as usize;
            node.syntax.node(next)
        };
        let first = self.syntax.node(self.index + 1);
        iter::successors(first, after).take_while(move |node| node.index < end)
    }

    pub fn part(self, kind: Kind) -> Option<Self> {
        self.parts().find(|part| part.kind() == kind)
    }

    /// The parts of all lists in this node: decorators, parameters, members and so on.
    pub fn listed(self) -> impl Iterator<Item = Self> + use<'a> {
        let lists = self.parts().filter(|part| part.kind() == Kind::List);
        lists.flat_map(Self::parts)
    }

    /// Everything inside, from top to bottom.
    pub fn within(self) -> impl Iterator<Item = Self> + use<'a> {
        let end = self.syntax.ends[self.index] as usize;
        (self.index + 1..end).filter_map(move |index| self.syntax.node(index))
    }

    /// The arguments of a call.
    pub fn arguments(self) -> Vec<Self> {
        let lists = self.parts().filter(|part| part.kind() == Kind::List);
        lists.last().into_iter().flat_map(Self::parts).collect()
    }

    /// The part that follows a mark such as `=` or `=>`.
    pub fn after(self, mark: &str) -> Option<Self> {
        let mark: Vec<_> = mark.encode_utf16().collect();
        self.parts().find(|part| {
            let before = self.syntax.units.get(..part.raw().start as usize);
            before.is_some_and(|before| before.ends_with(&mark))
        })
    }

    /// The node with the name of what this one declares.
    pub fn name(self) -> Option<Self> {
        self.parts().find(|part| {
            let kinds = [Kind::Name, Kind::Text, Kind::ComputedName, Kind::Number];
            kinds.contains(&part.kind())
        })
    }

    /// The text without the blanks and comments before it.
    pub fn text(self) -> String {
        let (start, end) = (self.start() as usize, self.raw().end as usize);
        String::from_utf16_lossy(self.syntax.units.get(start..end).unwrap_or_default())
    }

    /// Where the text starts, in UTF-16 units.
    pub fn start(self) -> u32 {
        let raw = self.raw();
        let units = self.syntax.units.get(raw.start as usize..raw.end as usize);
        raw.start + skip_blanks(units.unwrap_or_default())
    }

    /// From its first letter to its last, in UTF-16 units.
    pub fn range(self) -> Range<u32> {
        self.start()..self.raw().end
    }

    /// The same with the blanks and comments before it.
    pub fn full_range(self) -> Range<u32> {
        self.raw().start..self.raw().end
    }

    /// The line and column, both from 1.
    pub fn place(self) -> (u32, u32) {
        let start = self.start();
        let line = self.syntax.lines.partition_point(|line| *line <= start);
        let column = start - self.syntax.lines[line.max(1) - 1];
        (u32::try_from(line).unwrap_or(u32::MAX), column + 1)
    }

    fn raw(self) -> RawNode {
        self.syntax.nodes[self.index]
    }
}

fn skip_blanks(units: &[u16]) -> u32 {
    let is = |at: usize, letter: u8| units.get(at) == Some(&u16::from(letter));
    let mut at = 0;
    loop {
        let is_blank = units.get(at).is_some_and(|unit| {
            char::from_u32(u32::from(*unit)).is_some_and(|l| l.is_whitespace() || l == '\u{feff}')
        });
        if is_blank {
            at += 1;
        } else if is(at, b'/') && is(at + 1, b'/') {
            while at < units.len() && !is(at, b'\n') {
                at += 1;
            }
        } else if is(at, b'/') && is(at + 1, b'*') {
            at += 2;
            while at < units.len() && !(is(at, b'*') && is(at + 1, b'/')) {
                at += 1;
            }
            at += 2;
        } else {
            return u32::try_from(at.min(units.len())).unwrap_or(0);
        }
    }
}
