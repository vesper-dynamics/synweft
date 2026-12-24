//! A shared workspace for editing, conversation and review.
mod activity;
mod chrome;
mod files;
mod input;
mod keys;
mod markdown;
mod model;
mod plugins;
mod settings;
mod space;
mod surface;
mod workspace;

pub use workspace::{run, run_file, run_space};
