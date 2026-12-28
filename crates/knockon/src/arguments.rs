use std::ffi::OsString;
use std::path::PathBuf;

/// No folder that someone would open is called this.
pub const LEAD: &str = "--lead-terminal";

#[derive(Debug, PartialEq, Eq)]
pub enum Command {
    Open(Option<PathBuf>),
    Daemon(Option<PathBuf>),
    /// Answers a coding agent over its input and output.
    Mcp {
        folder: Option<PathBuf>,
        /// The project that the folder is a copy of.
        copy_of: Option<PathBuf>,
    },
    Ask(knockon_cli::Request),
    /// Runs a program as the leader of a new terminal. Only knockon itself asks for it.
    Lead(Vec<OsString>),
    Help,
    Version,
}

pub fn parse(arguments: impl Iterator<Item = OsString>) -> Result<Command, String> {
    let mut arguments = arguments.peekable();
    if arguments.next_if(|argument| argument == LEAD).is_some() {
        return Ok(Command::Lead(arguments.collect()));
    }
    if arguments.next_if(|argument| argument == "help").is_some() {
        return Ok(Command::Help);
    }
    if arguments.peek().is_some_and(knockon_cli::is_command) {
        return Ok(knockon_cli::parse(arguments)?.map_or(Command::Help, Command::Ask));
    }
    let is_server = |argument: &OsString| argument == "daemon" || argument == "mcp";
    let server = arguments.next_if(is_server);
    let mut folder = None;
    let mut copy_of = None;
    let is_mcp = server.as_ref().is_some_and(|server| server == "mcp");
    while let Some(argument) = arguments.next() {
        match argument.to_str() {
            Some("-h" | "--help") => return Ok(Command::Help),
            Some("-V" | "--version") => return Ok(Command::Version),
            Some("--copy-of") if is_mcp => {
                let project = arguments.next().ok_or("--copy-of needs a folder")?;
                copy_of = Some(project.into());
            }
            Some(option) if option.starts_with('-') => {
                return Err(format!("unknown option {option}"));
            }
            _ if folder.is_some() => return Err("expected only one folder".to_owned()),
            _ => folder = Some(argument.into()),
        }
    }
    Ok(match server {
        Some(_) if is_mcp => Command::Mcp { folder, copy_of },
        Some(_) => Command::Daemon(folder),
        None => Command::Open(folder),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parsed(arguments: &[&str]) -> Result<Command, String> {
        parse(arguments.iter().map(OsString::from))
    }

    #[test]
    fn reads_every_form() {
        assert_eq!(parsed(&[]), Ok(Command::Open(None)));
        assert_eq!(parsed(&["app"]), Ok(Command::Open(Some("app".into()))));
        assert_eq!(
            parsed(&["daemon", "app"]),
            Ok(Command::Daemon(Some("app".into())))
        );
        assert_eq!(parsed(&["daemon", "--help"]), Ok(Command::Help));
        let mcp = |folder: Option<&str>, copy_of: Option<&str>| {
            Ok(Command::Mcp {
                folder: folder.map(PathBuf::from),
                copy_of: copy_of.map(PathBuf::from),
            })
        };
        assert_eq!(parsed(&["mcp"]), mcp(None, None));
        let copy = ["mcp", "copy", "--copy-of", "app"];
        assert_eq!(parsed(&copy), mcp(Some("copy"), Some("app")));
        assert!(matches!(parsed(&["usages", "a"]), Ok(Command::Ask(_))));
        assert_eq!(parsed(&["usages", "--help"]), Ok(Command::Help));
        assert_eq!(
            parsed(&["./usages"]),
            Ok(Command::Open(Some("./usages".into())))
        );
        assert_eq!(parsed(&["-V"]), Ok(Command::Version));
        let words = vec!["ls".into(), "--help".into()];
        assert_eq!(parsed(&[LEAD, "ls", "--help"]), Ok(Command::Lead(words)));
    }

    #[test]
    fn refuses_what_it_does_not_know() {
        assert!(parsed(&["--fast"]).is_err());
        assert!(parsed(&["one", "two"]).is_err());
        assert!(parsed(&["mcp", "--copy-of"]).is_err());
        assert!(parsed(&["daemon", "--copy-of", "app"]).is_err());
    }
}
