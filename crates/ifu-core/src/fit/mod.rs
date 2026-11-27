//! Numerical fitting utilities.

pub mod linalg;
mod lm;

pub use lm::{LmConfig, LmResult, minimize};
