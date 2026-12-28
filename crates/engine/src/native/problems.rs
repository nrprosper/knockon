use std::path::{Path, PathBuf};

use knockon_protocol::{Location, Problem};
use serde_json::{Value, json};

use super::answers::{items, number};

const CODE: [&str; 8] = ["ts", "tsx", "mts", "cts", "js", "jsx", "mjs", "cjs"];

pub fn is_code(file: &Path) -> bool {
    let extension = file.extension().and_then(|extension| extension.to_str());
    extension.is_some_and(|extension| CODE.contains(&extension))
}

/// Reads the answer about one file, in the language server's words.
pub fn in_file(file: &Path, answer: &Value) -> Vec<Problem> {
    items(&answer["items"])
        .filter(|item| item["severity"] == json!(1))
        .filter_map(|item| {
            let message = item["message"].as_str()?.to_owned();
            let (start, end) = (&item["range"]["start"], &item["range"]["end"]);
            problem(file.to_owned(), start, end, &item["code"], message)
        })
        .collect()
}

/// Reads the answer about a whole project, in the words of the engine's own API.
pub fn in_project(answer: &Value) -> Vec<Problem> {
    items(answer)
        .filter(|item| item["category"] == json!(1))
        .filter_map(|item| {
            let file = PathBuf::from(item["fileName"].as_str()?);
            let (start, end) = (&item["startPosition"], &item["endPosition"]);
            problem(file, start, end, &item["code"], chain(item, 0))
        })
        .collect()
}

fn problem(
    file: PathBuf,
    start: &Value,
    end: &Value,
    code: &Value,
    message: String,
) -> Option<Problem> {
    Some(Problem {
        start: Location {
            file,
            line: number(&start["line"])? + 1,
            column: number(&start["character"])? + 1,
        },
        end_line: number(&end["line"])? + 1,
        end_column: number(&end["character"])? + 1,
        code: number(code)?,
        message,
    })
}

// A long explanation is a tree, and the language server indents it the same way.
fn chain(item: &Value, depth: usize) -> String {
    let text = item["text"].as_str().unwrap_or_default();
    let mut message = format!("{}{text}", "  ".repeat(depth));
    for next in items(&item["messageChain"]) {
        message.push('\n');
        message.push_str(&chain(next, depth + 1));
    }
    message
}
