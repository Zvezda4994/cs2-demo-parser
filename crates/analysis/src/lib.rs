//! Knows Counter-Strike, not bytes. `collect` turns a demo into a `Match`, and
//! everything else works on that.

pub mod collect;
pub mod heatmap;
mod math;
pub mod model;
pub mod review;
pub mod stats;
#[cfg(test)]
mod testing;
pub mod usage;
pub mod weapon;
pub mod winprob;

pub use collect::{load, Loader};
pub use model::Match;
