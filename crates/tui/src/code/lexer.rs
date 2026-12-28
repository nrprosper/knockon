use std::ops::Range;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Keyword,
    Name,
    /// A name that starts with a capital letter, such as a class or a decorator.
    Type,
    Text,
    Number,
    Comment,
}

/// A part of one line, in bytes. Whatever lies between tokens is punctuation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Token {
    pub kind: Kind,
    pub range: Range<usize>,
}

const KEYWORDS: [&str; 45] = [
    "await",
    "break",
    "case",
    "catch",
    "class",
    "const",
    "continue",
    "debugger",
    "default",
    "delete",
    "do",
    "else",
    "enum",
    "export",
    "extends",
    "false",
    "finally",
    "for",
    "function",
    "if",
    "implements",
    "import",
    "in",
    "instanceof",
    "interface",
    "let",
    "new",
    "null",
    "private",
    "protected",
    "public",
    "return",
    "static",
    "super",
    "switch",
    "this",
    "throw",
    "true",
    "try",
    "typeof",
    "undefined",
    "var",
    "void",
    "while",
    "yield",
];

// These are also common names, as in `request.type` or `get(id)`.
const SOMETIMES_KEYWORDS: [&str; 17] = [
    "abstract",
    "as",
    "async",
    "declare",
    "from",
    "get",
    "infer",
    "is",
    "keyof",
    "module",
    "namespace",
    "of",
    "override",
    "readonly",
    "satisfies",
    "set",
    "type",
];

/// Goes through a file line by line and remembers what is still open.
#[derive(Debug, Default)]
pub struct Lexer {
    in_comment: bool,
    in_template: bool,
    /// Open braces inside each `${`, innermost last.
    braces: Vec<usize>,
}

impl Lexer {
    pub fn line(&mut self, line: &str) -> Vec<Token> {
        let mut tokens = Vec::new();
        let mut at = 0;
        while at < line.len() {
            let start = at;
            let rest = &line[at..];
            let letter = rest.chars().next().unwrap_or(' ');
            let kind = if self.in_comment {
                at += rest.find("*/").map_or(rest.len(), |end| end + 2);
                self.in_comment = !line[start..at].ends_with("*/");
                Kind::Comment
            } else if self.in_template {
                at += self.template(rest);
                Kind::Text
            } else if rest.starts_with("//") {
                at = line.len();
                Kind::Comment
            } else if rest.starts_with("/*") {
                self.in_comment = true;
                at += 2;
                Kind::Comment
            } else if letter == '`' {
                self.in_template = true;
                at += 1;
                Kind::Text
            } else if letter == '"' || letter == '\'' {
                at += closed_by(rest, letter);
                Kind::Text
            } else if letter == '/' && starts_a_pattern(line, &tokens, at) {
                at += pattern(rest);
                Kind::Text
            } else if letter.is_ascii_digit() {
                let is_part = |letter: char| letter.is_alphanumeric() || "_.".contains(letter);
                at += rest.find(|letter| !is_part(letter)).unwrap_or(rest.len());
                Kind::Number
            } else if is_name(letter) {
                at += rest.find(|letter| !is_name(letter)).unwrap_or(rest.len());
                kind_of(line, start..at)
            } else {
                self.brace(letter);
                at += letter.len_utf8();
                continue;
            };
            tokens.push(Token {
                kind,
                range: start..at,
            });
        }
        tokens
    }

    // Returns how much of the text belongs to the template, up to its end or the next `${`.
    fn template(&mut self, rest: &str) -> usize {
        let mut letters = rest.char_indices();
        while let Some((index, letter)) = letters.next() {
            match letter {
                '\\' => drop(letters.next()),
                '`' => {
                    self.in_template = false;
                    return index + 1;
                }
                '$' if rest[index + 1..].starts_with('{') => {
                    self.in_template = false;
                    self.braces.push(0);
                    return index + 2;
                }
                _ => {}
            }
        }
        rest.len()
    }

    fn brace(&mut self, letter: char) {
        let Some(open) = self.braces.last_mut() else {
            return;
        };
        match letter {
            '{' => *open += 1,
            '}' if *open == 0 => {
                self.braces.pop();
                self.in_template = true;
            }
            '}' => *open -= 1,
            _ => {}
        }
    }
}

fn is_name(letter: char) -> bool {
    letter.is_alphanumeric() || letter == '_' || letter == '$'
}

fn kind_of(line: &str, range: Range<usize>) -> Kind {
    let name = &line[range.clone()];
    let is_member = line[..range.start].ends_with('.') && !line[..range.start].ends_with("..");
    let next = line[range.end..].trim_start().chars().next();
    let is_plain_name = next.is_none_or(|next| ":?(),;=.)]}!<".contains(next));
    let is_keyword =
        KEYWORDS.contains(&name) || SOMETIMES_KEYWORDS.contains(&name) && !is_plain_name;
    match name.chars().next() {
        _ if is_keyword && !is_member => Kind::Keyword,
        Some(first) if first.is_uppercase() && name.chars().any(char::is_lowercase) => Kind::Type,
        _ => Kind::Name,
    }
}

fn closed_by(rest: &str, quote: char) -> usize {
    let mut letters = rest.char_indices().skip(1);
    while let Some((index, letter)) = letters.next() {
        if letter == '\\' {
            letters.next();
        } else if letter == quote {
            return index + 1;
        }
    }
    rest.len()
}

// After a value `/` divides, and anywhere else it starts a regular expression.
fn starts_a_pattern(line: &str, tokens: &[Token], at: usize) -> bool {
    let before = line[..at].trim_end();
    let is_after_token = tokens
        .last()
        .filter(|token| token.range.end == before.len());
    match is_after_token {
        Some(token) => token.kind == Kind::Keyword && &line[token.range.clone()] != "this",
        None => !before.ends_with([')', ']', '}', '>']) && !before.ends_with('<'),
    }
}

fn pattern(rest: &str) -> usize {
    let mut in_class = false;
    let mut letters = rest.char_indices().skip(1);
    while let Some((index, letter)) = letters.next() {
        match letter {
            '\\' => drop(letters.next()),
            '[' => in_class = true,
            ']' => in_class = false,
            '/' if !in_class => {
                let flags = &rest[index + 1..];
                let end = flags.find(|letter: char| !letter.is_ascii_lowercase());
                return index + 1 + end.unwrap_or(flags.len());
            }
            _ => {}
        }
    }
    1
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(text: &str) -> Vec<(Kind, &str)> {
        let mut lexer = Lexer::default();
        text.split('\n')
            .flat_map(|line| {
                let tokens = lexer.line(line);
                tokens
                    .into_iter()
                    .map(move |token| (token.kind, &line[token.range]))
            })
            .collect()
    }

    #[test]
    fn tells_keywords_types_and_names_apart() {
        use Kind::{Keyword, Name, Number, Type};
        assert_eq!(
            read("export type Id = typeof user.type | 0x1F;"),
            [
                (Keyword, "export"),
                (Keyword, "type"),
                (Type, "Id"),
                (Keyword, "typeof"),
                (Name, "user"),
                (Name, "type"),
                (Number, "0x1F"),
            ]
        );
        assert_eq!(read("get(MAX)"), [(Name, "get"), (Name, "MAX")]);
    }

    #[test]
    fn names_inside_a_template_are_still_names() {
        use Kind::{Name, Text};
        assert_eq!(
            read("`a ${fn({ b })} c\nd` + e"),
            [
                (Text, "`"),
                (Text, "a ${"),
                (Name, "fn"),
                (Name, "b"),
                (Text, " c"),
                (Text, "d`"),
                (Name, "e"),
            ]
        );
    }

    #[test]
    fn comments_span_lines_and_patterns_are_not_divisions() {
        use Kind::{Comment, Name, Text};
        assert_eq!(
            read("a /* one\ntwo */ b // c"),
            [
                (Name, "a"),
                (Comment, "/*"),
                (Comment, " one"),
                (Comment, "two */"),
                (Name, "b"),
                (Comment, "// c"),
            ]
        );
        assert_eq!(
            read("x = /[/']+/g, a / b / c"),
            [
                (Name, "x"),
                (Text, "/[/']+/g"),
                (Name, "a"),
                (Name, "b"),
                (Name, "c"),
            ]
        );
    }

    #[test]
    fn unfinished_and_foreign_text_is_harmless() {
        for text in [
            "'open",
            "`",
            "/",
            "/*",
            "\\",
            "ключ + 名前",
            "}}",
            "'\\",
            "`\\",
        ] {
            read(text);
        }
        assert_eq!(read("ключ")[0], (Kind::Name, "ключ"));
    }
}
