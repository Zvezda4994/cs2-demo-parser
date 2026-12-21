//! Knows Counter-Strike, not bytes. `collect` turns a demo into a `Match`, and
//! everything else works on that.

pub mod collect;
pub mod model;
pub mod weapon;

pub use collect::load;
pub use model::Match;
