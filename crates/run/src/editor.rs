use std::path::Path;
use std::process::Command;
use std::{env, io};

/// How an editor takes a line number, and whether it needs the terminal.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Style {
    PlusLine,
    Colon,
    GuiGoto,
    GuiColon,
    GuiLine,
    Unknown,
}

#[derive(Debug)]
pub struct Editor {
    program: String,
    arguments: Vec<String>,
    style: Style,
}

impl Editor {
    /// The user's editor: `$VISUAL`, then `$EDITOR`.
    pub fn from_environment() -> Option<Self> {
        ["VISUAL", "EDITOR"]
            .iter()
            .filter_map(|name| env::var(name).ok())
            .find_map(|value| Self::parse(&value))
    }

    fn parse(value: &str) -> Option<Self> {
        let mut words = value.split_whitespace().map(str::to_owned);
        let program = words.next()?;
        let name = Path::new(&program).file_name()?.to_str()?;
        let style = match name {
            "vi" | "vim" | "nvim" | "nano" | "emacs" | "emacsclient" | "kak" | "micro" | "joe"
            | "ne" => Style::PlusLine,
            "hx" | "helix" => Style::Colon,
            "code" | "code-insiders" | "codium" | "cursor" | "windsurf" => Style::GuiGoto,
            "zed" | "zeditor" | "subl" => Style::GuiColon,
            "webstorm" | "idea" | "phpstorm" | "pycharm" | "goland" => Style::GuiLine,
            _ => Style::Unknown,
        };
        Some(Self {
            program,
            arguments: words.collect(),
            style,
        })
    }

    pub fn needs_terminal(&self) -> bool {
        !matches!(
            self.style,
            Style::GuiGoto | Style::GuiColon | Style::GuiLine
        )
    }

    pub fn command(&self, file: &Path, line: u32) -> Command {
        let mut command = Command::new(&self.program);
        command.args(&self.arguments);
        let mut at_line = file.as_os_str().to_owned();
        at_line.push(format!(":{line}"));
        match self.style {
            Style::PlusLine => command.arg(format!("+{line}")).arg(file),
            Style::Colon | Style::GuiColon => command.arg(at_line),
            Style::GuiGoto => command.arg("--goto").arg(at_line),
            Style::GuiLine => command.args(["--line", &line.to_string()]).arg(file),
            Style::Unknown => command.arg(file),
        };
        command
    }
}

pub fn missing_editor() -> io::Error {
    io::Error::other("set $EDITOR to open files, for example: export EDITOR=nvim")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn opened(editor: &str) -> (Vec<String>, bool) {
        let editor = Editor::parse(editor).unwrap();
        let command = editor.command(Path::new("/app/a b.ts"), 7);
        let words = [command.get_program()]
            .into_iter()
            .chain(command.get_args())
            .map(|word| word.to_str().unwrap().to_owned())
            .collect();
        (words, editor.needs_terminal())
    }

    #[test]
    fn opens_each_editor_at_the_line() {
        let words = |words: &[&str]| words.iter().map(|word| (*word).to_owned()).collect();
        for (editor, wanted, needs_terminal) in [
            ("nvim", words(&["nvim", "+7", "/app/a b.ts"]), true),
            (
                "/usr/bin/hx",
                words(&["/usr/bin/hx", "/app/a b.ts:7"]),
                true,
            ),
            (
                "code --wait",
                words(&["code", "--wait", "--goto", "/app/a b.ts:7"]),
                false,
            ),
            (
                "webstorm",
                words(&["webstorm", "--line", "7", "/app/a b.ts"]),
                false,
            ),
            ("my-editor", words(&["my-editor", "/app/a b.ts"]), true),
        ] {
            let wanted: (Vec<String>, bool) = (wanted, needs_terminal);
            assert_eq!(opened(editor), wanted, "{editor}");
        }
    }

    #[test]
    fn an_empty_setting_is_no_editor() {
        assert!(Editor::parse("  ").is_none());
    }
}
