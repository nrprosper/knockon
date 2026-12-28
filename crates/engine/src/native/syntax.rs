//! Reads the syntax trees that the engine sends, and turns its offsets into lines.

use serde_json::Value;

use crate::{Kind, RawNode, Syntax};

// The layout of version 10, from `api/node/protocol.js` in the TypeScript package.
const NODES_AT: usize = 40;
const NODE_SIZE: usize = 28;
const LIST: u32 = u32::MAX;

/// Every node of one file, the outer ones first.
pub struct Tree {
    nodes: Vec<Node>,
}

#[derive(Clone, Copy, Debug)]
struct Node {
    kind: u32,
    start: u32,
    end: u32,
    parent: u32,
}

impl Tree {
    pub fn read(answer: &Value) -> Option<Self> {
        let bytes = decode(answer["data"].as_str()?)?;
        let number = |at: usize| {
            let bytes = bytes.get(at..at + 4)?;
            Some(u32::from_le_bytes(bytes.try_into().ok()?))
        };
        let first = number(NODES_AT)? as usize;
        let nodes = (first..bytes.len().saturating_sub(NODE_SIZE - 1)).step_by(NODE_SIZE);
        let nodes = nodes.map(|at| {
            Some(Node {
                kind: number(at)?,
                start: number(at + 4)?,
                end: number(at + 8)?,
                parent: number(at + 16)?,
            })
        });
        Some(Self {
            nodes: nodes.collect::<Option<_>>()?,
        })
    }

    pub fn with_text(self, text: &str) -> Syntax {
        let nodes = self.nodes.into_iter().map(|node| RawNode {
            kind: kind(node.kind),
            start: node.start,
            end: node.end,
            parent: node.parent,
        });
        Syntax::new(text, nodes.collect())
    }

    /// The number of the smallest node at an offset.
    pub fn at(&self, offset: u32) -> Option<usize> {
        let holds = |node: &Node| node.kind != LIST && (node.start..node.end).contains(&offset);
        self.nodes.iter().rposition(holds)
    }

    /// Where a node starts and ends. Blanks and comments before it are included.
    pub fn span(&self, node: usize) -> Option<(u32, u32)> {
        let node = self.nodes.get(node)?;
        Some((node.start, node.end))
    }
}

// The numbers of `SyntaxKind` in TypeScript 7.1.2. A test reads one of each.
fn kind(number: u32) -> Kind {
    match number {
        LIST => Kind::List,
        8 => Kind::Number,
        10 | 14 => Kind::Text,
        15 => Kind::TemplateStart,
        16 | 17 => Kind::TemplateRest,
        39 => Kind::Plus,
        55 => Kind::And,
        56 => Kind::Or,
        57 => Kind::Question,
        60 => Kind::IfNull,
        79 => Kind::Name,
        107 => Kind::Super,
        125 => Kind::Static,
        167 => Kind::QualifiedName,
        168 => Kind::ComputedName,
        170 => Kind::Parameter,
        171 => Kind::Decorator,
        172 => Kind::PropertySignature,
        173 => Kind::Property,
        174 => Kind::MethodSignature,
        175 => Kind::Method,
        177 => Kind::Constructor,
        178 => Kind::Getter,
        184 => Kind::TypeName,
        210 => Kind::Array,
        211 => Kind::Object,
        212 => Kind::Member,
        213 => Kind::Element,
        214 => Kind::Call,
        215 => Kind::New,
        217 => Kind::TypeCast,
        218 => Kind::Brackets,
        219 | 220 | 263 => Kind::Function,
        224 => Kind::Await,
        227 => Kind::Binary,
        228 => Kind::Conditional,
        229 => Kind::Template,
        231 => Kind::Spread,
        232 | 264 => Kind::Class,
        234 => Kind::BaseType,
        235 => Kind::As,
        236 => Kind::NotNull,
        239 => Kind::Satisfies,
        240 => Kind::TemplatePart,
        242 => Kind::Block,
        244 => Kind::VariableStatement,
        254 => Kind::Return,
        261 => Kind::Variable,
        262 => Kind::Variables,
        267 => Kind::Enum,
        273 => Kind::Import,
        274 => Kind::ImportClause,
        275 => Kind::ImportStar,
        277 => Kind::ImportName,
        279 => Kind::Export,
        282 => Kind::ExportName,
        299 => Kind::Extends,
        303 => Kind::Assignment,
        304 => Kind::Shorthand,
        305 => Kind::SpreadMember,
        306 => Kind::EnumMember,
        307 => Kind::File,
        _ => Kind::Other,
    }
}

fn decode(text: &str) -> Option<Vec<u8>> {
    let mut bytes = Vec::with_capacity(text.len() / 4 * 3);
    let (mut bits, mut held) = (0_u32, 0);
    for letter in text.bytes().take_while(|letter| *letter != b'=') {
        let value = match letter {
            b'A'..=b'Z' => letter - b'A',
            b'a'..=b'z' => letter - b'a' + 26,
            b'0'..=b'9' => letter - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => return None,
        };
        bits = (bits << 6) | u32::from(value);
        held += 6;
        if held >= 8 {
            held -= 8;
            bytes.push(u8::try_from((bits >> held) & 0xff).ok()?);
        }
    }
    Some(bytes)
}

/// Knows on which line each offset is. Everything counts in UTF-16, like the engine does.
pub struct Offsets {
    units: Vec<u16>,
    lines: Vec<u32>,
}

impl Offsets {
    pub fn new(text: &str) -> Self {
        let units: Vec<_> = text.encode_utf16().collect();
        let ends = (1..)
            .zip(&units)
            .filter(|(_, unit)| **unit == u16::from(b'\n'));
        let lines = std::iter::once(0).chain(ends.map(|(at, _)| at)).collect();
        Self { units, lines }
    }

    pub fn offset(&self, line: u32, column: u32) -> Option<u32> {
        let line = self.lines.get(line.checked_sub(1)? as usize)?;
        Some(line + column.checked_sub(1)?)
    }

    /// The line and column of the name that a span ends with.
    pub fn name(&self, (start, end): (u32, u32)) -> Option<(u32, u32)> {
        let units = self.units.get(start as usize..end as usize)?;
        let is_quote = |unit: u16| b"'\"`".map(u16::from).contains(&unit);
        let (name, end) = match units {
            [name @ .., quote] if is_quote(*quote) => (name, end - 1),
            name => (name, end),
        };
        let is_part = |unit: u16| {
            let letter = char::from_u32(u32::from(unit));
            letter.is_none_or(|letter| letter.is_alphanumeric() || "_$#".contains(letter))
        };
        let length = name.iter().rev().take_while(|unit| is_part(**unit)).count();
        let at = end - u32::try_from(length).ok()?;
        let line = self.lines.partition_point(|line| *line <= at);
        let column = at - self.lines.get(line.checked_sub(1)?)?;
        Some((u32::try_from(line).ok()?, column + 1))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_all_lengths() {
        for (text, bytes) in [("", ""), ("YQ==", "a"), ("YWI=", "ab"), ("YWI/", "ab?")] {
            assert_eq!(decode(text).unwrap(), bytes.as_bytes());
        }
        assert_eq!(decode("a b"), None);
    }

    #[test]
    fn names_are_found_after_blanks_and_wide_letters() {
        let offsets = Offsets::new("const ü = '😀';\n  // hi\n  user.größe;\nusers['find'];\n");
        let end = offsets.offset(3, 13).unwrap();
        assert_eq!(offsets.name((end - 7, end)), Some((3, 8)));
        let end = offsets.offset(4, 13).unwrap();
        assert_eq!(offsets.name((end - 6, end)), Some((4, 8)));
        assert_eq!(offsets.name((0, 900)), None);
    }
}
