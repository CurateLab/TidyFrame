//! TidyFrame: core library of the photo sorter.
pub mod classify;
pub mod cli;
pub mod config;
pub mod execute;
pub mod flatten;
pub mod groups;
pub mod gui;
pub mod hashing;
pub mod log;
pub mod perf;
pub mod pipeline;
pub mod plan;
pub mod quality;
pub mod raw;
pub mod resources;
pub mod review;
pub mod palette;
pub mod theme;
pub mod scan;
pub mod update;
#[cfg(windows)]
mod window_fit;
