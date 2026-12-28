use std::path::{Path, PathBuf};
use std::process::Command;
use std::{env, io};

/// Editors with a window, and what people call them. The first one found is used.
const WITH_WINDOW: [(&str, &str); 14] = [
    ("webstorm", "WebStorm"),
    ("idea", "IntelliJ IDEA"),
    ("code", "VS Code"),
    ("cursor", "Cursor"),
    ("windsurf", "Windsurf"),
    ("zed", "Zed"),
    ("zeditor", "Zed"),
    ("codium", "VSCodium"),
    ("code-insiders", "VS Code Insiders"),
    ("subl", "Sublime Text"),
    ("phpstorm", "PhpStorm"),
    ("pycharm", "PyCharm"),
    ("goland", "GoLand"),
    ("rustrover", "RustRover"),
];

/// Where JetBrains Toolbox puts its commands. Programs started from a menu often don't see it.
const TOOLBOX: &str = ".local/share/JetBrains/Toolbox/scripts";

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

impl Style {
    fn of(name: &str) -> Self {
        match name {
            "vi" | "vim" | "nvim" | "nano" | "emacs" | "emacsclient" | "kak" | "micro" | "joe"
            | "ne" => Style::PlusLine,
            "hx" | "helix" => Style::Colon,
            "code" | "code-insiders" | "codium" | "cursor" | "windsurf" => Style::GuiGoto,
            "zed" | "zeditor" | "subl" => Style::GuiColon,
            "webstorm" | "idea" | "phpstorm" | "pycharm" | "goland" | "rustrover" => Style::GuiLine,
            _ => Style::Unknown,
        }
    }
}

#[derive(Clone, Debug)]
pub struct Editor {
    program: String,
    arguments: Vec<String>,
    style: Style,
}

impl Editor {
    /// The user's editor: `$VISUAL`, then `$EDITOR`.
    fn from_environment() -> Option<Self> {
        ["VISUAL", "EDITOR"]
            .iter()
            .filter_map(|name| env::var(name).ok())
            .find_map(|value| Self::parse(&value))
    }

    /// The editor for a program in a terminal. Over SSH there is no screen for a window.
    pub fn for_terminal() -> Option<Self> {
        let has_screen = ["WAYLAND_DISPLAY", "DISPLAY"]
            .iter()
            .any(|name| env::var_os(name).is_some_and(|value| !value.is_empty()));
        Self::from_environment().or_else(|| Self::with_window().filter(|_| has_screen))
    }

    /// An editor with a window of its own: the user's, or else one that is installed.
    pub fn with_window() -> Option<Self> {
        let chosen = Self::from_environment().filter(|editor| !editor.needs_terminal());
        chosen.or_else(|| {
            let path = env::var_os("PATH").unwrap_or_default();
            let mut folders: Vec<_> = env::split_paths(&path).collect();
            folders.extend(env::home_dir().map(|home| home.join(TOOLBOX)));
            Self::installed(&folders)
        })
    }

    fn installed(folders: &[PathBuf]) -> Option<Self> {
        let mut programs = WITH_WINDOW.iter().flat_map(|(program, _)| {
            let places = folders.iter();
            places.map(move |folder| folder.join(program))
        });
        let program = programs.find(|program| program.is_file())?;
        Some(Self {
            style: Style::of(program.file_name()?.to_str()?),
            program: program.to_str()?.to_owned(),
            arguments: Vec::new(),
        })
    }

    /// What people call it.
    pub fn name(&self) -> &str {
        let name = Path::new(&self.program).file_name();
        let name = name.and_then(|name| name.to_str()).unwrap_or_default();
        let known = WITH_WINDOW.iter().find(|(program, _)| *program == name);
        known.map_or(name, |(_, called)| called)
    }

    /// Reads a setting such as `code --wait`.
    pub fn parse(value: &str) -> Option<Self> {
        let mut words = value.split_whitespace().map(str::to_owned);
        let program = words.next()?;
        let name = Path::new(&program).file_name()?.to_str()?;
        let style = Style::of(name);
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
    fn finds_an_installed_editor_and_knows_its_name() {
        let folder = env::temp_dir().join(format!("knockon-editors-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let folders = [PathBuf::from("/nowhere"), folder.clone()];
        assert!(Editor::installed(&folders).is_none());
        std::fs::write(folder.join("code"), "").unwrap();
        std::fs::write(folder.join("webstorm"), "").unwrap();
        let editor = Editor::installed(&folders).unwrap();
        std::fs::remove_dir_all(&folder).unwrap();
        assert_eq!(editor.name(), "WebStorm");
        assert!(!editor.needs_terminal());
        assert_eq!(Editor::parse("/usr/bin/nvim").unwrap().name(), "nvim");
    }

    #[test]
    fn an_empty_setting_is_no_editor() {
        assert!(Editor::parse("  ").is_none());
    }
}
