//! The terminal interface. It draws first and talks to the daemon and Git afterwards.

mod app;
mod code;
mod dialogs;
mod editor;
mod effect;
mod event;
mod fuzzy;
mod help;
mod input;
mod jobs;
mod keys;
mod lookup;
mod questions;
mod refactoring;
mod runner;
mod running;
mod screens;
#[cfg(test)]
mod tests;
mod text;
mod theme;
mod view;
mod widgets;
mod work;

pub use runner::run;
