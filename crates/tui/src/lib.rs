//! The terminal interface. It draws first and talks to the daemon afterwards.

mod app;
mod event;
mod runner;
mod theme;
mod view;

pub use runner::run;
