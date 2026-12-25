use std::ffi::OsString;
use std::path::PathBuf;

#[derive(Debug, PartialEq, Eq)]
pub enum Command {
    Open(Option<PathBuf>),
    Daemon(Option<PathBuf>),
    Help,
    Version,
}

pub fn parse(arguments: impl Iterator<Item = OsString>) -> Result<Command, String> {
    let mut arguments = arguments.peekable();
    let is_daemon = arguments.next_if(|argument| argument == "daemon").is_some();
    let mut folder = None;
    for argument in arguments {
        match argument.to_str() {
            Some("-h" | "--help") => return Ok(Command::Help),
            Some("-V" | "--version") => return Ok(Command::Version),
            Some(option) if option.starts_with('-') => {
                return Err(format!("unknown option {option}"));
            }
            _ if folder.is_some() => return Err("expected only one folder".to_owned()),
            _ => folder = Some(argument.into()),
        }
    }
    Ok(if is_daemon {
        Command::Daemon(folder)
    } else {
        Command::Open(folder)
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
        assert_eq!(parsed(&["-V"]), Ok(Command::Version));
    }

    #[test]
    fn refuses_what_it_does_not_know() {
        assert!(parsed(&["--fast"]).is_err());
        assert!(parsed(&["one", "two"]).is_err());
    }
}
