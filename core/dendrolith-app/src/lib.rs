//! The app without a window. It has no files and no threads: what it needs
//! of the world it asks for as effects.

pub mod app;
pub mod commands;
pub mod deeds;
pub mod effects;
pub mod jobs;
pub mod menus;
pub mod model;
pub mod page;
pub mod palette;
pub mod run;
pub mod settings;
pub mod state;
pub mod tr;

pub use dendrolith_git as git;
