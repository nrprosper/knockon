const FENCE: &str = "```";

/// Turns the server's Markdown into a signature, a blank line and plain documentation.
pub fn plain(markdown: &str) -> Option<String> {
    let markdown = markdown.trim();
    let Some(code) = markdown.strip_prefix(FENCE) else {
        return (!markdown.is_empty()).then(|| without_links(markdown));
    };
    let (_, code) = code.split_once('\n')?;
    let (signature, rest) = code
        .split_once("\n```")
        .unwrap_or((code.trim_end_matches(FENCE), ""));
    let documentation = without_links(rest.trim());
    if documentation.is_empty() {
        return Some(signature.to_owned());
    }
    Some(format!("{signature}\n\n{documentation}"))
}

// `[text](address)` becomes `text`.
fn without_links(text: &str) -> String {
    let mut plain = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(middle) = rest.find("](") {
        let (Some(start), Some(length)) = (rest[..middle].rfind('['), rest[middle..].find(')'))
        else {
            break;
        };
        plain.push_str(&rest[..start]);
        plain.push_str(&rest[start + 1..middle]);
        rest = &rest[middle + length + 1..];
    }
    plain + rest
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn separates_the_signature_from_the_documentation() {
        let markdown =
            "```typescript\nfunction a(): B\n```\nSee [the docs](https://a.b/c) or [d](e).\n";
        assert_eq!(
            plain(markdown).unwrap(),
            "function a(): B\n\nSee the docs or d."
        );
        assert_eq!(plain("```typescript\nlet a: 1\n```").unwrap(), "let a: 1");
        assert_eq!(plain(" \n"), None);
    }

    #[test]
    fn odd_brackets_stay_as_they_are() {
        for text in ["a[0](b", "](", "f(a)[1]", "é [é"] {
            assert_eq!(without_links(text), text);
        }
    }
}
