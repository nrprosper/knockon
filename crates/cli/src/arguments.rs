use std::ffi::OsString;
use std::path::PathBuf;

use knockon_ask::{NestPart, Question, Target};
use knockon_protocol::ImpactScope;

pub const HELP: &str = "\
Ask about a project:
  knockon symbols TEXT          classes, functions and methods with a name like TEXT
  knockon describe SYMBOL       type, documentation, declaration and implementations
  knockon usages SYMBOL         every place that uses it
  knockon outline FILE          everything that a file declares
  knockon problems [FILE...]    type errors in these files, or in those you edited
  knockon problems --all        type errors in the whole project
  knockon impact                what your edits break, and the routes and tests they reach
  knockon impact --staged       the same for staged edits, --branch for the whole branch
  knockon routes [WORDS]        NestJS routes with their guards
  knockon modules [WORDS]       NestJS modules
  knockon providers [WORDS]     NestJS providers and who uses them

Change it, after a preview and your yes:
  knockon rename SYMBOL NAME
  knockon move FROM TO
  knockon undo

SYMBOL is a name such as UsersService.findOne, or a place such as src/users.ts:findOne,
src/users.ts:15:findOne or src/users.ts:15:3.

Options:
  --json             answer as JSON
  --project FOLDER   ask about another project than the one you are in

The exit code is 1 when something is broken or was not written, and 2 when there is no answer.";

const COMMANDS: [&str; 12] = [
    "symbols",
    "describe",
    "usages",
    "outline",
    "problems",
    "impact",
    "routes",
    "modules",
    "providers",
    "rename",
    "move",
    "undo",
];

#[derive(Debug, PartialEq, Eq)]
pub struct Request {
    pub question: Question,
    pub project: Option<PathBuf>,
    pub is_json: bool,
}

pub fn is_command(word: &OsString) -> bool {
    COMMANDS.iter().any(|command| word == command)
}

/// Reads a command and what follows it. Nothing when only help is wanted.
pub fn parse(words: impl Iterator<Item = OsString>) -> Result<Option<Request>, String> {
    let mut words = words.map(|word| {
        let unreadable = |word: OsString| format!("can't read {}", word.display());
        word.into_string().map_err(unreadable)
    });
    let command = words.next().transpose()?.unwrap_or_default();
    let (mut project, mut is_json) = (None, false);
    let (mut flags, mut values) = (Vec::new(), Vec::new());
    let mut is_only_values = false;
    while let Some(word) = words.next().transpose()? {
        match word.as_str() {
            _ if is_only_values || !word.starts_with('-') => values.push(word),
            "--" => is_only_values = true,
            "-h" | "--help" => return Ok(None),
            "--json" => is_json = true,
            "--project" => {
                let folder = words.next().transpose()?;
                project = Some(folder.ok_or("--project needs a folder")?.into());
            }
            _ => flags.push(word),
        }
    }
    let question = question(&command, &mut flags, values)?;
    if let Some(flag) = flags.first() {
        return Err(format!("{command} has no option {flag}"));
    }
    Ok(Some(Request {
        question,
        project,
        is_json,
    }))
}

fn question(
    command: &str,
    flags: &mut Vec<String>,
    values: Vec<String>,
) -> Result<Question, String> {
    let mut has = |flag: &str| {
        let before = flags.len();
        flags.retain(|known| known != flag);
        flags.len() < before
    };
    let one = |what: &str| match values.as_slice() {
        [value] => Ok(value.clone()),
        _ => Err(format!("{command} needs one {what}")),
    };
    let none = || match values.first() {
        Some(value) => Err(format!("{command} doesn't take {value}")),
        None => Ok(()),
    };
    let symbol = || one("symbol").map(|symbol| Target::parse(&symbol));
    let words = || Some(values.join(" ")).filter(|words| !words.is_empty());
    Ok(match command {
        "symbols" => Question::Symbols(one("text")?),
        "describe" => Question::Describe(symbol()?),
        "usages" => Question::Usages(symbol()?),
        "outline" => Question::Outline(one("file")?.into()),
        "problems" if has("--all") => {
            none()?;
            Question::AllProblems
        }
        "problems" => Question::Problems(values.into_iter().map(Into::into).collect()),
        "impact" => {
            none()?;
            Question::Impact(match (has("--staged"), has("--branch")) {
                (true, true) => return Err("choose --staged or --branch".to_owned()),
                (true, false) => ImpactScope::Staged,
                (false, true) => ImpactScope::Branch,
                (false, false) => ImpactScope::Uncommitted,
            })
        }
        "routes" => Question::Nest(NestPart::Routes, words()),
        "modules" => Question::Nest(NestPart::Modules, words()),
        "providers" => Question::Nest(NestPart::Providers, words()),
        "rename" => match values.as_slice() {
            [symbol, name] => Question::Rename(Target::parse(symbol), name.clone()),
            _ => return Err("rename needs a symbol and its new name".to_owned()),
        },
        "move" => match values.as_slice() {
            [from, to] => Question::Move(from.into(), to.into()),
            _ => return Err("move needs a file or folder and its new place".to_owned()),
        },
        "undo" => {
            none()?;
            Question::Undo
        }
        _ => return Err(format!("there is no command {command}")),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parsed(words: &str) -> Result<Option<Request>, String> {
        parse(words.split(' ').map(OsString::from))
    }

    fn question(words: &str) -> Question {
        parsed(words).unwrap().unwrap().question
    }

    #[test]
    fn every_command_in_the_help_is_known() {
        for command in COMMANDS {
            assert!(HELP.contains(&format!("knockon {command}")), "{command}");
            assert!(is_command(&command.into()));
            assert_eq!(parsed(&format!("{command} --help")), Ok(None));
            assert!(parsed(&format!("{command} --fast a b")).is_err());
        }
    }

    #[test]
    fn reads_questions() {
        let target = Target::parse("A.run");
        assert_eq!(question("usages A.run"), Question::Usages(target.clone()));
        let rename = Question::Rename(target, "go".to_owned());
        assert_eq!(question("rename A.run go"), rename);
        assert_eq!(question("problems --all"), Question::AllProblems);
        assert_eq!(
            question("problems a.ts"),
            Question::Problems(vec!["a.ts".into()])
        );
        assert_eq!(
            question("impact --staged"),
            Question::Impact(ImpactScope::Staged)
        );
        let routes = Question::Nest(NestPart::Routes, Some("GET users".to_owned()));
        assert_eq!(question("routes GET users"), routes);
        let request = parsed("impact --json --project app").unwrap().unwrap();
        assert!(request.is_json && request.project == Some("app".into()));
    }

    #[test]
    fn says_what_is_missing() {
        let refused = [
            "usages",
            "usages a b",
            "rename a",
            "move a",
            "undo a",
            "impact --staged --branch",
            "routes --project",
        ];
        for words in refused {
            assert!(parsed(words).is_err(), "{words}");
        }
    }
}
