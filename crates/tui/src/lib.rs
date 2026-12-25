//! The terminal interface. It draws first and talks to the daemon and Git afterwards.

mod app;
mod dialogs;
mod editor;
mod effect;
mod event;
mod git;
mod input;
mod jobs;
mod runner;
mod screens;
#[cfg(test)]
mod tests;
mod text;
mod theme;
mod view;
mod widgets;

pub use runner::run;
