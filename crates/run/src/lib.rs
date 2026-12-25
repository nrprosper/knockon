//! Finds what a project can run, and runs it in terminals of its own.

mod command;
mod packages;
mod shell;
mod tests;

pub use command::Program;
pub use packages::{Package, Script, read_packages};
pub use tests::{Plan, Test, plan_tests};
