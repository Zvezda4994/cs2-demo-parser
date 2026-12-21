//! Writes demo files for the tests.
//!
//! Real demos can't go into the repository: they are large and have the names
//! and Steam IDs of other people in them. So the tests that need a whole file,
//! the fuzz tests and CI use a made-up match of four players and two rounds. I
//! wrote down in `match_file` what happens in it, so tests can compare with that.
//!
//! This can't replace the real demos. The writer has the same understanding of
//! the format as the parser, so an error in that understanding would be in both.

pub mod bits;
pub mod fuzz;
mod game;
pub mod writer;

pub use game::{match_file, PLAYERS};
