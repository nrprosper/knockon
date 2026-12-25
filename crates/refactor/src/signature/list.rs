//! Lists between parentheses: how they are found, taken apart and written again.

use std::ops::Range;

use crate::text::Text;

/// Where a list is, and how it is written.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct List {
    /// What is between the parentheses, or the whole list when it has none.
    pub inside: Range<usize>,
    pub has_parentheses: bool,
}

impl List {
    pub fn outside(&self) -> Range<usize> {
        match self.has_parentheses {
            true => self.inside.start - 1..self.inside.end + 1,
            false => self.inside.clone(),
        }
    }

    /// The blanks in front of the first item, when each has its own line.
    pub fn indent<'a>(&self, text: &'a Text) -> &'a str {
        let old = text.slice(self.inside.clone());
        let first = self.inside.start + (old.len() - old.trim_start().len());
        text.indent(text.line(first))
    }

    /// Writes new items the way the old ones were written.
    pub fn write(&self, text: &Text, items: &[String]) -> String {
        let old = text.slice(self.inside.clone());
        let is_tall = old.trim_start_matches([' ', '\t', '\r']).starts_with('\n');
        if items.is_empty() {
            return "()".to_owned();
        }
        if !is_tall {
            return format!("({})", items.join(", "));
        }
        let indent = self.indent(text);
        let break_ = if old.contains("\r\n") { "\r\n" } else { "\n" };
        let comma = if old.trim_end().ends_with(',') {
            ","
        } else {
            ""
        };
        let last_line = &old[old.trim_end().len()..];
        let items = items.join(&format!(",{break_}{indent}"));
        format!("({break_}{indent}{items}{comma}{last_line})")
    }
}

/// Skips blanks and comments.
pub fn skip_blanks(text: &str, mut at: usize) -> usize {
    loop {
        let rest = &text[at..];
        let blanks = rest.len() - rest.trim_start().len();
        if blanks > 0 {
            at += blanks;
        } else if rest.starts_with("//") {
            at += rest.find('\n').unwrap_or(rest.len());
        } else if rest.starts_with("/*") {
            at += rest.find("*/").map_or(rest.len(), |end| end + 2);
        } else {
            return at;
        }
    }
}

/// The byte after the bracket that closes the one at `open`.
pub fn after_bracket(text: &str, open: usize) -> Option<usize> {
    let bytes = text.as_bytes();
    let is_angle = bytes.get(open) == Some(&b'<');
    let mut waiting = Vec::new();
    let mut at = open;
    while at < bytes.len() {
        at = match bytes[at] {
            b'/' if matches!(bytes.get(at + 1), Some(b'/' | b'*')) => {
                skip_blanks(text, at).max(at + 1)
            }
            quote @ (b'\'' | b'"') => after_quote(bytes, at + 1, quote)?,
            b'`' => after_template(text, at + 1)?,
            b'(' | b'[' | b'{' => {
                waiting.push(bytes[at]);
                at + 1
            }
            b'<' if is_angle => {
                waiting.push(b'<');
                at + 1
            }
            // The arrow of a function type closes nothing.
            b'>' if is_angle && bytes[at - 1] != b'=' => {
                waiting.pop();
                at + 1
            }
            b')' | b']' | b'}' => {
                waiting.pop();
                at + 1
            }
            _ => at + 1,
        };
        if waiting.is_empty() {
            return Some(at);
        }
    }
    None
}

fn after_quote(bytes: &[u8], mut at: usize, quote: u8) -> Option<usize> {
    while *bytes.get(at)? != quote {
        at += if bytes[at] == b'\\' { 2 } else { 1 };
    }
    Some(at + 1)
}

fn after_template(text: &str, mut at: usize) -> Option<usize> {
    let bytes = text.as_bytes();
    loop {
        at = match *bytes.get(at)? {
            b'`' => return Some(at + 1),
            b'\\' => at + 2,
            b'$' if bytes.get(at + 1) == Some(&b'{') => after_bracket(text, at + 1)?,
            _ => at + 1,
        };
    }
}

/// The list that starts at the next parenthesis. Type arguments before it are skipped.
pub fn list_at(text: &str, at: usize) -> Option<List> {
    let mut open = skip_blanks(text, at);
    if text[open..].starts_with("?.") {
        open = skip_blanks(text, open + 2);
    }
    if text[open..].starts_with('<') {
        open = skip_blanks(text, after_bracket(text, open)?);
    }
    if !text[open..].starts_with('(') {
        return None;
    }
    let end = after_bracket(text, open)?;
    Some(List {
        inside: open + 1..end - 1,
        has_parentheses: true,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn inside(text: &str) -> Option<&str> {
        list_at(text, 0).map(|list| &text[list.inside])
    }

    #[test]
    fn the_right_parenthesis_ends_a_list() {
        assert_eq!(inside(" (a, b) => (c)"), Some("a, b"));
        assert_eq!(
            inside("(f(')'), `)${g(`)`)}`) + 1"),
            Some("f(')'), `)${g(`)`)}`")
        );
        assert_eq!(inside("(/* ) */ a, // )\n b)"), Some("/* ) */ a, // )\n b"));
        assert_eq!(
            inside("<T extends (x: 1) => Map<A, B>>(a: T)"),
            Some("a: T")
        );
        assert_eq!(inside("?.(a)"), Some("a"));
        assert_eq!(inside("('it\\'s)', b)"), Some("'it\\'s)', b"));
        assert_eq!((inside("a => a"), inside("(a")), (None, None));
    }

    #[test]
    fn a_list_keeps_its_shape() {
        let write = |old: &str, items: &[&str]| {
            let text = Text::new(old.to_owned());
            let items: Vec<_> = items.iter().map(|item| (*item).to_owned()).collect();
            list_at(old, 0).unwrap().write(&text, &items)
        };
        assert_eq!(write("(a)", &["b", "c"]), "(b, c)");
        assert_eq!(write("(a)", &[]), "()");
        assert_eq!(
            write("(\n    a,\n    b,\n  )", &["b", "a"]),
            "(\n    b,\n    a,\n  )"
        );
        assert_eq!(write("(\n  a\n)", &["b", "c"]), "(\n  b,\n  c\n)");
    }
}
