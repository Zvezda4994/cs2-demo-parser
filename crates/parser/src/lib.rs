//! Parser for Counter-Strike 2 demo files. See SPEC.md for the file format.

pub mod bits;
pub mod error;
pub mod frame;

pub use error::{ParseError, Result};

/// Structs generated from the .proto files.
#[allow(clippy::all, clippy::unwrap_used, clippy::expect_used, clippy::panic)]
pub mod proto {
    include!(concat!(env!("OUT_DIR"), "/_.rs"));
}
