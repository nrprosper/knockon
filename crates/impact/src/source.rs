use std::collections::HashMap;
use std::ops::Range;

use knockon_engine::{Declaration, Role};

/// The text of one file, with what it declares and imports.
#[derive(Debug, Default)]
pub struct Source {
    text: String,
    lines: Vec<Range<usize>>,
    pub declarations: Vec<Declaration>,
    imports: Vec<Range<u32>>,
}

impl Source {
    pub fn new(text: String, declarations: Vec<Declaration>) -> Self {
        let mut lines = Vec::new();
        let mut start = 0;
        for line in text.split_inclusive('\n') {
            lines.push(start..start + line.trim_end_matches(['\n', '\r']).len());
            start += line.len();
        }
        let mut source = Self {
            text,
            lines,
            declarations,
            imports: Vec::new(),
        };
        source.imports = source.find_imports();
        source
    }

    pub fn line(&self, number: u32) -> &str {
        let index = (number as usize).wrapping_sub(1);
        self.lines
            .get(index)
            .map_or("", |range| &self.text[range.clone()])
    }

    pub fn line_count(&self) -> u32 {
        u32::try_from(self.lines.len()).unwrap_or(u32::MAX)
    }

    pub fn imports(&self) -> &[Range<u32>] {
        &self.imports
    }

    /// Imports, and exports that only pass on what another file declares.
    pub fn is_import(&self, line: u32) -> bool {
        self.imports.iter().any(|lines| lines.contains(&line))
    }

    fn find_imports(&self) -> Vec<Range<u32>> {
        let mut found = Vec::new();
        let mut open = None;
        for number in 1..=self.line_count() {
            let line = self.line(number).trim();
            // A module has a list called `imports`.
            let after = line.strip_prefix("import");
            let is_import =
                after.is_some_and(|after| after.starts_with([' ', '{', '*', '\'', '"']));
            let starts = is_import
                || line.starts_with("export {")
                || line.starts_with("export *")
                || line.starts_with("export type {");
            if open.is_none() && starts {
                open = Some(number);
            }
            let Some(first) = open else { continue };
            let is_whole =
                line.ends_with(';') || line.contains(" from ") || line.ends_with(['\'', '"', '}']);
            if is_whole {
                found.push(first..number + 1);
                open = None;
            }
        }
        found
    }

    /// The smallest declaration around a line.
    pub fn innermost(&self, line: u32) -> Option<usize> {
        let around = self.declarations.iter().enumerate();
        around
            .filter(|(_, declaration)| declaration.lines.contains(&line))
            .max_by_key(|(_, declaration)| declaration.symbol.depth)
            .map(|(index, _)| index)
    }

    /// Parameters of a constructor can be properties too. They count as the constructor here.
    pub fn constructor_around(&self, line: u32) -> Option<usize> {
        let mut found = self.declarations.iter();
        found.position(|found| found.symbol.name == "constructor" && found.lines.contains(&line))
    }

    /// Whether a class has members that no other object can have.
    pub fn has_private_members(&self, index: usize) -> bool {
        let mut lines = self.declarations[index].lines.clone();
        lines.any(|line| {
            let line = self.line(line).trim_start();
            line.starts_with('#')
                || line
                    .split(|letter: char| !letter.is_alphanumeric())
                    .any(|word| matches!(word, "private" | "protected"))
        })
    }

    pub fn parent(&self, index: usize) -> Option<usize> {
        let depth = self.declarations[index].symbol.depth;
        let mut before = self.declarations[..index].iter();
        before.rposition(|found| found.symbol.depth < depth)
    }

    /// Finds the test around a line. Its name is made of all descriptions above it.
    pub fn test_around(&self, line: u32) -> Option<(usize, String)> {
        let mut index = self.innermost(line)?;
        while self.declarations[index].role != Role::Test {
            index = self.parent(index)?;
        }
        let mut names = Vec::new();
        let mut above = Some(index);
        while let Some(found) = above {
            names.push(description(&self.declarations[found].symbol.name));
            above = self.parent(found);
        }
        names.reverse();
        Some((index, names.join(" › ")))
    }

    /// Names that stay the same between two versions of a file, such as `Users.find`.
    pub fn keys(&self) -> Vec<String> {
        let mut seen: HashMap<String, u32> = HashMap::new();
        let mut keys: Vec<String> = Vec::with_capacity(self.declarations.len());
        for (index, declaration) in self.declarations.iter().enumerate() {
            let mut key = declaration.symbol.name.clone();
            if let Some(parent) = self.parent(index) {
                key = format!("{}.{key}", keys[parent]);
            }
            // Overloads and merged interfaces share a name.
            let count = seen.entry(key.clone()).or_default();
            *count += 1;
            if *count > 1 {
                key = format!("{key}#{count}");
            }
            keys.push(key);
        }
        keys
    }
}

// `it('works', …)` becomes `works`.
fn description(call: &str) -> &str {
    let quoted = call.find(['\'', '"', '`']).and_then(|start| {
        let quote = &call[start..=start];
        let end = call.rfind(quote)?;
        call.get(start + 1..end)
    });
    quoted.filter(|text| !text.is_empty()).unwrap_or(call)
}

/// Whether a line does something: it isn't blank, a comment or only brackets.
pub fn is_code(line: &str) -> bool {
    let line = line.trim();
    let is_comment = ["//", "/*", "*"].iter().any(|mark| line.starts_with(mark));
    !is_comment && line.contains(|letter: char| letter.is_alphanumeric())
}

#[cfg(test)]
pub mod tests {
    use knockon_protocol::{OutlineSymbol, SymbolKind};

    use super::*;

    pub fn declared(name: &str, lines: Range<u32>, depth: u32, role: Role) -> Declaration {
        let kind = match (role, depth) {
            (Role::Symbol, 0) => SymbolKind::Class,
            (Role::Symbol, _) => SymbolKind::Method,
            _ => SymbolKind::Function,
        };
        let symbol = OutlineSymbol {
            name: name.to_owned(),
            kind,
            line: lines.start,
            column: 1,
            depth,
        };
        Declaration {
            symbol,
            lines,
            role,
        }
    }

    #[test]
    fn imports_can_span_lines() {
        let text = "import a from 'a';\nimport {\n  b,\n} from 'b';\nimport 'c';\nexport * from './d';\nexport { x } from './e'\nexport class E {}\nconst f = import('f');\n";
        let source = Source::new(text.to_owned(), Vec::new());
        let imports: Vec<_> = (1..=9).filter(|line| source.is_import(*line)).collect();
        assert_eq!(imports, [1, 2, 3, 4, 5, 6, 7]);
    }

    #[test]
    fn a_list_called_imports_is_no_import() {
        let text = "@Module({\n  imports: [\n    Users,\n  ],\n})\nimporter();\nimport{a}from'a'\n";
        let source = Source::new(text.to_owned(), Vec::new());
        let imports: Vec<_> = (1..=7).filter(|line| source.is_import(*line)).collect();
        assert_eq!(imports, [7]);
    }

    #[test]
    fn finds_what_is_around_a_line() {
        let declarations = vec![
            declared("describe('Users')", 1..9, 0, Role::Test),
            declared("beforeEach()", 2..4, 1, Role::Callback),
            declared("it.skip(\"it's found\")", 4..8, 1, Role::Test),
            declared("Helper", 9..12, 0, Role::Symbol),
        ];
        let source = Source::new(String::new(), declarations);
        let name = |line| source.test_around(line).map(|(_, name)| name);
        assert_eq!(name(3).as_deref(), Some("Users"));
        assert_eq!(name(5).as_deref(), Some("Users › it's found"));
        assert_eq!(name(10), None);
        assert_eq!(source.innermost(20), None);
    }

    #[test]
    fn overloads_have_their_own_key() {
        let declarations = vec![
            declared("A", 1..9, 0, Role::Symbol),
            declared("b", 2..3, 1, Role::Symbol),
            declared("b", 3..4, 1, Role::Symbol),
        ];
        let source = Source::new(String::new(), declarations);
        assert_eq!(source.keys(), ["A", "A.b", "A.b#2"]);
    }

    #[test]
    fn brackets_and_comments_are_not_code() {
        for line in ["", "  }", "});", "// note", " * note", "/** note */"] {
            assert!(!is_code(line), "{line}");
        }
        assert!(is_code("  return 1; // note"));
    }
}
