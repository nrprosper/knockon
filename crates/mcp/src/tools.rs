use std::path::PathBuf;

use knockon_ask::{Answer, AskError, NestPart, Project, Question, Target};
use knockon_protocol::{ImpactScope, NewParameter};
use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

/// Longer lists fill the memory of an agent and rarely help it.
const ROWS: usize = 200;

const NAMES: [&str; 10] = [
    "find_symbol",
    "describe_symbol",
    "find_usages",
    "outline_file",
    "check_files",
    "check_impact",
    "read_nest_app",
    "preview_rename",
    "preview_move",
    "preview_parameters",
];

pub fn is_known(name: &str) -> bool {
    NAMES.contains(&name)
}

pub fn list() -> Value {
    NAMES.iter().map(|name| describe(name)).collect()
}

fn describe(name: &str) -> Value {
    let (title, description, properties, required) = match name {
        "find_symbol" => (
            "Find a symbol",
            "Finds classes, functions, methods, types and variables of the project by name. Parts \
             of a name and small gaps work too.",
            json!({ "name": text("All or part of the name, such as findOne") }),
            vec!["name"],
        ),
        "describe_symbol" => (
            "Describe a symbol",
            "Gives the type and documentation of a symbol, where it is declared, and what \
             implements it when it is an interface or abstract.",
            symbol(json!({})),
            vec!["symbol"],
        ),
        "find_usages" => (
            "Find usages",
            "Finds every place that uses a symbol, with its line of code. It follows imports, \
             aliases and types, so other symbols with the same name don't show up.",
            symbol(json!({})),
            vec!["symbol"],
        ),
        "outline_file" => (
            "Outline a file",
            "Lists everything that a file declares, with line numbers. Cheaper than reading it.",
            json!({ "file": text("Path from the project's root") }),
            vec!["file"],
        ),
        "check_files" => (
            "Check for type errors",
            "Reports type and syntax errors in files. Without files, it checks those with \
             uncommitted edits.",
            json!({ "files": {
                "type": "array",
                "items": { "type": "string" },
                "description": "Paths from the project's root",
            } }),
            vec![],
        ),
        "check_impact" => (
            "Check what the edits break",
            "Compares the edits with Git and reports only what they cause: new type errors in the \
             whole project, NestJS providers that went missing, lost routes and guards, and the \
             routes and tests that run the changed code. Call it after editing.",
            json!({ "scope": {
                "type": "string",
                "enum": ["uncommitted", "staged", "branch"],
                "description": "Which edits. All uncommitted ones by default",
            } }),
            vec![],
        ),
        "read_nest_app" => (
            "Read the NestJS app",
            "Lists the routes with their full path, handler and guards, or the modules, or the \
             providers with the classes that use them. Also reports providers that Nest will not \
             find when it starts. The app isn't run.",
            json!({
                "part": {
                    "type": "string",
                    "enum": ["routes", "modules", "providers"],
                },
                "filter": text("Keep only entries that mention all of these words"),
            }),
            vec!["part"],
        ),
        "preview_rename" => (
            "Preview a rename",
            "Shows every edit that renaming a symbol needs, what it would break, and places to \
             look at by hand. Writes nothing.",
            symbol(json!({ "new_name": text("The new name, without its class") })),
            vec!["symbol", "new_name"],
        ),
        "preview_move" => (
            "Preview a move",
            "Shows every import that changes when a file or folder moves, and what that would \
             break. Writes nothing.",
            json!({
                "from": text("Path from the project's root"),
                "to": text("The new path, with the file name"),
            }),
            vec!["from", "to"],
        ),
        _ => (
            "Preview other parameters",
            "Shows how the function, everything that shares its signature and all its calls change \
             with other parameters. Without new parameters, it lists the present ones. Writes \
             nothing.",
            symbol(json!({ "parameters": {
                "type": "array",
                "description": "The whole new list, in order",
                "items": {
                    "type": "object",
                    "properties": {
                        "from": {
                            "type": "integer",
                            "minimum": 0,
                            "description": "Its place in the present list, from 0. Leave it out \
                                            for a new parameter",
                        },
                        "text": text("The whole parameter, such as amount: number"),
                        "argument": text("What existing calls pass for a new parameter"),
                    },
                    "required": ["text"],
                    "additionalProperties": false,
                },
            } })),
            vec!["symbol"],
        ),
    };
    json!({
        "name": name,
        "title": title,
        "description": description,
        "inputSchema": {
            "type": "object",
            "properties": properties,
            "required": required,
            "additionalProperties": false,
        },
        "annotations": {
            "readOnlyHint": true,
            "openWorldHint": false,
        },
    })
}

fn text(description: &str) -> Value {
    json!({ "type": "string", "description": description })
}

/// The arguments that point at a symbol, and some more.
fn symbol(mut more: Value) -> Value {
    more["symbol"] = text("Its name, such as UsersService.findOne");
    more["file"] = text("A file that declares or uses it, when the name alone isn't clear");
    more["line"] = json!({
        "type": "integer",
        "minimum": 1,
        "description": "A line of that file that mentions it",
    });
    more
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SymbolArguments {
    symbol: String,
    file: Option<PathBuf>,
    line: Option<u32>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct FindArguments {
    name: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct OutlineArguments {
    file: PathBuf,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct FilesArguments {
    #[serde(default)]
    files: Vec<PathBuf>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ImpactArguments {
    #[serde(default)]
    scope: ImpactScope,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct NestArguments {
    part: Part,
    filter: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
enum Part {
    Routes,
    Modules,
    Providers,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RenameArguments {
    symbol: String,
    file: Option<PathBuf>,
    line: Option<u32>,
    new_name: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct MoveArguments {
    from: PathBuf,
    to: PathBuf,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ParameterArguments {
    symbol: String,
    file: Option<PathBuf>,
    line: Option<u32>,
    parameters: Option<Vec<ParameterArgument>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ParameterArgument {
    from: Option<u32>,
    text: String,
    argument: Option<String>,
}

pub fn question(name: &str, arguments: Value) -> Result<Question, AskError> {
    Ok(match name {
        "find_symbol" => Question::Symbols(read::<FindArguments>(arguments)?.name),
        "describe_symbol" => {
            let SymbolArguments { symbol, file, line } = read(arguments)?;
            Question::Describe(target(symbol, file, line))
        }
        "find_usages" => {
            let SymbolArguments { symbol, file, line } = read(arguments)?;
            Question::Usages(target(symbol, file, line))
        }
        "outline_file" => Question::Outline(read::<OutlineArguments>(arguments)?.file),
        "check_files" => Question::Problems(read::<FilesArguments>(arguments)?.files),
        "check_impact" => Question::Impact(read::<ImpactArguments>(arguments)?.scope),
        "read_nest_app" => {
            let NestArguments { part, filter } = read(arguments)?;
            let part = match part {
                Part::Routes => NestPart::Routes,
                Part::Modules => NestPart::Modules,
                Part::Providers => NestPart::Providers,
            };
            Question::Nest(part, filter)
        }
        "preview_rename" => {
            let asked: RenameArguments = read(arguments)?;
            let target = target(asked.symbol, asked.file, asked.line);
            Question::Rename(target, asked.new_name)
        }
        "preview_move" => {
            let MoveArguments { from, to } = read(arguments)?;
            Question::Move(from, to)
        }
        _ => {
            let asked: ParameterArguments = read(arguments)?;
            let target = target(asked.symbol, asked.file, asked.line);
            match asked.parameters {
                None => Question::Parameters(target),
                Some(parameters) => {
                    let new = |parameter: ParameterArgument| NewParameter {
                        from: parameter.from,
                        text: parameter.text,
                        argument: parameter.argument,
                    };
                    Question::ChangeParameters(target, parameters.into_iter().map(new).collect())
                }
            }
        }
    })
}

fn read<T: DeserializeOwned>(arguments: Value) -> Result<T, AskError> {
    let arguments = match arguments {
        Value::Null => json!({}),
        arguments => arguments,
    };
    serde_json::from_value(arguments)
        .map_err(|error| AskError::new(format!("these arguments don't fit: {error}")))
}

fn target(symbol: String, file: Option<PathBuf>, line: Option<u32>) -> Target {
    // Agents also write the place into the name, as in `src/users.ts:findOne`.
    if file.is_none() {
        return Target::parse(&symbol);
    }
    Target {
        name: Some(symbol),
        file,
        line,
        column: None,
    }
}

/// How a person can write what this server only shows.
pub fn how_to_write(question: &Question) -> Option<String> {
    match question {
        Question::Rename(target, name) => Some(format!(
            "knockon rename {} {}",
            quoted(&words(target)),
            quoted(name)
        )),
        Question::Move(from, to) => {
            let (from, to) = (from.display().to_string(), to.display().to_string());
            Some(format!("knockon move {} {}", quoted(&from), quoted(&to)))
        }
        _ => None,
    }
}

pub fn shown(answer: &Answer, project: &Project, command: Option<String>) -> String {
    let mut text = answer.text(project, Some(ROWS));
    if let Some(command) = command.filter(|_| answer.plan().is_some()) {
        text.push_str(&format!(
            "\nOnly the user can write this, after seeing it: {command}\n"
        ));
    }
    text
}

fn words(target: &Target) -> String {
    let file = target.file.iter().map(|file| file.display().to_string());
    let line = target.line.iter().map(ToString::to_string);
    let name = target.name.iter().cloned();
    file.chain(line).chain(name).collect::<Vec<_>>().join(":")
}

fn quoted(word: &str) -> String {
    let is_plain = |letter: char| letter.is_ascii_alphanumeric() || "._-/:@".contains(letter);
    if !word.is_empty() && !word.starts_with('-') && word.chars().all(is_plain) {
        return word.to_owned();
    }
    format!("'{}'", word.replace('\'', r"'\''"))
}
