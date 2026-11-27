//! A small FITS reader and writer covering what IFU cubes and catalogs need:
//! headers (including CONTINUE long strings), image HDUs of every standard
//! BITPIX with BSCALE/BZERO, and binary tables.
//!
//! The reader is streaming: bytes are pushed in arbitrary chunks and each
//! HDU's data is decoded on the fly or skipped, so a caller only pays memory
//! for the HDUs it keeps.

mod header;
mod stream;
mod table;
pub mod write;

pub use header::{Header, Value};
pub use stream::{Hdu, HduData, Keep, StreamReader, read_all};
pub use table::{Column, Table};

/// FITS files are organised in blocks of this many bytes.
pub const BLOCK: usize = 2880;
/// Every header card is this many bytes.
pub const CARD: usize = 80;
