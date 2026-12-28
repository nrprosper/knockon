//! Just enough of the shell's language to change the words of a script.

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Word {
    /// As written, quotes included.
    pub raw: String,
    pub text: String,
}

/// Splits a script into the part before its last command, and the words of that command.
pub fn last_command(script: &str) -> (&str, Vec<Word>) {
    let mut words = Vec::new();
    let mut word: Option<Word> = None;
    let mut start = 0;
    let mut quote = None;
    let mut is_escaped = false;
    for (index, letter) in script.char_indices() {
        let is_open = quote.is_some() || is_escaped;
        if !is_open && matches!(letter, '&' | '|' | ';' | '\n') {
            words.clear();
            word = None;
            start = index + letter.len_utf8();
            continue;
        }
        if !is_open && letter.is_whitespace() {
            words.extend(word.take());
            continue;
        }
        let current = word.get_or_insert_with(|| Word {
            raw: String::new(),
            text: String::new(),
        });
        current.raw.push(letter);
        if is_escaped {
            is_escaped = false;
        } else if letter == '\\' && quote != Some('\'') {
            is_escaped = true;
            continue;
        } else if quote == Some(letter) {
            quote = None;
            continue;
        } else if quote.is_none() && matches!(letter, '\'' | '"') {
            quote = Some(letter);
            continue;
        }
        current.text.push(letter);
    }
    words.extend(word);
    (script[..start].trim_end(), words)
}

/// Puts quotes around a word when the shell would read it differently without them.
pub fn quoted(word: &str) -> String {
    let is_plain = |letter: char| letter.is_alphanumeric() || "-_./=:@%+,".contains(letter);
    if !word.is_empty() && word.chars().all(is_plain) {
        return word.to_owned();
    }
    format!("'{}'", word.replace('\'', r"'\''"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn texts(script: &str) -> (&str, Vec<String>) {
        let (before, words) = last_command(script);
        (before, words.into_iter().map(|word| word.text).collect())
    }

    #[test]
    fn finds_the_words_of_the_last_command() {
        let (before, words) = texts(r#"tsc -b && A="x y" jest 'src/**/*.ts' a\ b "it's; fine""#);
        assert_eq!(before, "tsc -b &&");
        assert_eq!(words, ["A=x y", "jest", "src/**/*.ts", "a b", "it's; fine"]);
        assert_eq!(texts(""), ("", vec![]));
    }

    #[test]
    fn quotes_only_what_needs_it() {
        assert_eq!(quoted("src/users.spec.ts"), "src/users.spec.ts");
        assert_eq!(quoted("it's (new)$"), r"'it'\''s (new)$'");
        assert_eq!(quoted(""), "''");
    }
}
