//! Core data handling and analysis for IFU See It.
//!
//! Pure Rust with no WebAssembly dependencies, so everything here is tested
//! natively with `cargo test`. The `ifu-wasm` crate is a thin binding layer.

pub mod cosmology;
pub mod cube;
pub mod fit;
pub mod fits;
pub mod kinematics;
pub mod render;
pub mod synthetic;

use std::fmt;

/// Library version, used to key cached analysis results.
pub fn version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}

#[derive(Debug, Clone, PartialEq)]
pub enum Error {
    /// Malformed or unsupported FITS content.
    Fits(String),
    /// The file is valid FITS but not the dataset layout we expected.
    Format(String),
    /// Invalid input to an analysis or rendering routine.
    Input(String),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Fits(m) => write!(f, "FITS error: {m}"),
            Error::Format(m) => write!(f, "unexpected dataset format: {m}"),
            Error::Input(m) => write!(f, "invalid input: {m}"),
        }
    }
}

impl std::error::Error for Error {}

pub type Result<T> = std::result::Result<T, Error>;
