pub mod ai;
pub mod analytics;
pub mod cli;
mod cli_extra;
pub mod compute;
pub mod config;
pub mod diff;
pub mod domain;
pub mod error;
pub mod formula;
pub mod grid;
pub mod ops;
pub mod quality;
pub mod shell;
pub mod storage;
pub mod tui;

pub use config::Config;
pub use error::{AppError, AppResult};
