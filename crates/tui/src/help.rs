//! The keys behind `?`: those of the current screen, then those that work everywhere.

use crate::app::{App, Page, Tab};

pub type Keys = &'static [(&'static str, &'static str)];

pub const EVERYWHERE: Keys = &[
    ("f s", "find a file, find a symbol"),
    ("1-7", "the screens that are named at the top"),
    ("j k", "move, also with the arrow keys"),
    ("g G", "first and last, ctrl+d and ctrl+u by half a page"),
    ("U", "undo the last refactoring, after a preview"),
    ("r q", "refresh, quit"),
];

const CHANGES: Keys = &[
    ("space", "stage or unstage a file, section or hunk"),
    ("a u", "stage all, unstage all"),
    ("c C", "commit, or write the message in your editor"),
    ("tab", "between the files and the diff"),
    ("enter", "open the code at a line of the diff"),
    ("n p", "next and previous change in a diff"),
    ("H L", "scroll sideways"),
    ("e b", "open in your editor, who changed each line"),
];

const HISTORY: Keys = &[
    ("tab", "between the commits and the diff"),
    ("enter", "open the code at a line of the diff"),
    ("n p", "next and previous change in a diff"),
    ("H L", "scroll sideways"),
    ("e b", "open in your editor, who changed each line"),
];

const BRANCHES: Keys = &[
    ("enter", "switch, after showing which files change"),
    ("N", "new branch"),
];

const PROBLEMS: Keys = &[
    ("a", "check the whole project, or only your changes"),
    ("enter", "open the code"),
    ("e", "open in your editor"),
    ("t", "let the project's own TypeScript confirm the errors"),
];

const IMPACT: Keys = &[
    ("tab", "between the changes and what they reach"),
    ("enter", "open the code"),
    ("e", "open in your editor"),
    ("t", "run the selected test, or all that the change reaches"),
    ("a", "all edits, only staged ones, or the whole branch"),
];

const NEST: Keys = &[
    ("a", "routes, modules, providers"),
    ("/", "show only what fits some words"),
    ("tab", "between the list and the details"),
    ("enter", "open the code"),
    ("e", "open in your editor"),
];

const RUN: Keys = &[
    ("enter", "run a script, or type in a running program"),
    ("ctrl+g", "leave the terminal, every other key goes to it"),
    ("t", "open a terminal"),
    ("x R", "stop or remove, run again"),
    ("tab", "between the list and the output, to scroll it"),
    (
        "n p",
        "next and previous place in the code that the output names",
    ),
    ("e", "open such a place in your editor, or with enter here"),
    ("v", "keep on screen beside the others"),
    ("/", "show only what fits some words"),
];

const BLAME: Keys = &[
    ("enter", "open the commit of a line"),
    ("e", "open in your editor"),
    ("esc", "back"),
];

const CODE: Keys = &[
    ("h l", "previous and next name"),
    ("enter", "go to the definition, or from there to the usages"),
    ("u", "everything that uses the name"),
    ("i", "what implements it"),
    ("o", "everything in this file"),
    (
        "t T",
        "run the test under the cursor, or the whole test file",
    ),
    ("R P", "rename it, change its parameters"),
    ("M", "move this file or its folder"),
    ("H L", "scroll sideways"),
    ("e b", "open in your editor, who changed each line"),
    ("esc", "back"),
];

const PLACES: Keys = &[
    ("enter", "open the code"),
    ("e", "open in your editor"),
    ("esc", "back"),
];

const PREVIEW: Keys = &[
    ("y", "write these changes"),
    ("n p", "next and previous change"),
    ("H L", "scroll sideways"),
    ("tab", "between the changes and what needs a look"),
    ("e", "open such a place in your editor"),
    ("esc", "back, nothing is written"),
];

const SIGNATURE: Keys = &[
    ("p", "preview the change"),
    ("enter", "edit a parameter"),
    ("a", "add one below"),
    ("d", "remove it, or bring it back"),
    ("J K", "move it down or up"),
    ("esc", "back, nothing is written"),
];

pub fn keys_of(app: &App) -> Keys {
    match (app.pages.last(), app.tab) {
        (Some(Page::Blame(_)), _) => BLAME,
        (Some(Page::Code(_)), _) => CODE,
        (Some(Page::Places(_)), _) => PLACES,
        (Some(Page::Preview(_)), _) => PREVIEW,
        (Some(Page::Signature(_)), _) => SIGNATURE,
        (Some(Page::Run), _) | (None, Tab::Run) => RUN,
        (None, Tab::Changes) => CHANGES,
        (None, Tab::History) => HISTORY,
        (None, Tab::Branches) => BRANCHES,
        (None, Tab::Problems) => PROBLEMS,
        (None, Tab::Impact) => IMPACT,
        (None, Tab::Nest) => NEST,
    }
}
