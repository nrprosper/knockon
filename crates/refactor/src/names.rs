use std::ops::Range;

use crate::error::{Result, refuse};

// `await` and the like can be names in some places, but never good ones.
const RESERVED: [&str; 48] = [
    "arguments",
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
    "eval",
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
    "package",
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
    "void",
    "while",
    "with",
    "yield",
];

pub fn is_letter(letter: char) -> bool {
    letter.is_alphanumeric() || "_$\u{200c}\u{200d}".contains(letter)
}

/// Refuses what can't be a name. A private name keeps its `#`.
pub fn check(old: &str, new: &str) -> Result<()> {
    if new == old {
        return refuse(format!("{old} already has this name"));
    }
    let plain = new.strip_prefix('#').unwrap_or(new);
    if new.starts_with('#') != old.starts_with('#') {
        return refuse("Only private names start with #, and they always do");
    }
    let is_name = plain.chars().all(is_letter) && !plain.starts_with(|l: char| l.is_numeric());
    if plain.is_empty() || !is_name {
        return refuse(format!("“{new}” can't be a name"));
    }
    Ok(())
}

/// Words of the language. Only members can have them as a name, as in `users.delete()`.
pub fn is_reserved(name: &str) -> bool {
    RESERVED.contains(&name)
}

/// The name around a byte.
pub fn name_at(text: &str, byte: usize) -> Option<Range<usize>> {
    let is_part = |letter: char| is_letter(letter) || letter == '#';
    let before = text.get(..byte)?.trim_end_matches(is_part).len();
    let rest = &text[before..];
    let end = before + (rest.len() - rest.trim_start_matches(is_part).len());
    (before < end).then_some(before..end)
}

/// Where a name stands in a text as a whole word.
pub fn find_word(text: &str, name: &str) -> Option<usize> {
    let is_free = |at: usize| {
        !text[..at].ends_with(is_letter) && !text[at + name.len()..].starts_with(is_letter)
    };
    let mut found = text.match_indices(name);
    found.find(|(at, _)| is_free(*at)).map(|(at, _)| at)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_names_are_accepted() {
        for name in ["user", "$user", "_1", "Élan", "async"] {
            assert!(check("old", name).is_ok(), "{name}");
        }
        for name in ["", "old", "1a", "a b", "a-b", "#a", "a.b", "a;b"] {
            assert!(check("old", name).is_err(), "{name}");
        }
        assert!(check("#old", "#new").is_ok());
        assert!(check("#old", "new").is_err());
    }

    #[test]
    fn names_are_found_as_whole_words() {
        assert_eq!(name_at("a.#user;", 3), Some(2..7));
        assert_eq!(name_at("a + b", 2), None);
        assert_eq!(find_word("mailer: mail", "mail"), Some(8));
        assert_eq!(find_word("mailer", "mail"), None);
    }
}
