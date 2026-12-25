//! Finds what a project can run, and runs it in terminals of its own.

mod command;
mod editor;
mod packages;
mod places;
mod shell;
mod terminal;
mod tests;

pub use command::Program;
pub use editor::{Editor, missing_editor};
pub use packages::{Package, Script, read_packages};
pub use places::{Place, Printed, find_places};
pub use terminal::{
    Cell, Color, Exit, Screen, Scroll, Size, Terminal, TerminalEvent, become_leader,
};
pub use tests::{Plan, Test, plan_tests};
