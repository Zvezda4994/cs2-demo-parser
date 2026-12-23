//! Parser for Counter-Strike 2 demo files. See SPEC.md for the file format.
//!
//! ```no_run
//! use demo_parser::{DemoParser, DemoState, GameEvent, Visitor};
//!
//! struct PrintKills;
//! impl Visitor for PrintKills {
//!     fn event(&mut self, state: &DemoState, event: &GameEvent) {
//!         if event.name() == "player_death" {
//!             println!("{} {:?}", state.tick, event.str("weapon"));
//!         }
//!     }
//! }
//!
//! let data = std::fs::read("match.dem")?;
//! DemoParser::new(&data)?.run(&mut PrintKills)?;
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! ```

pub mod bits;
pub mod demo;
pub mod entity;
pub mod error;
pub mod event;
pub mod fieldpath;
pub mod frame;
pub mod quantized;
pub mod schema;
pub mod string_table;
pub mod value;

pub use demo::{DemoParser, DemoState, DemoStream, Visitor};
pub use entity::{Entity, EntityChange};
pub use error::{ParseError, Result};
pub use event::{EventValue, GameEvent};
pub use fieldpath::FieldPath;
pub use value::Value;

/// Structs generated from the .proto files.
#[allow(clippy::all, clippy::unwrap_used, clippy::expect_used, clippy::panic)]
pub mod proto {
    include!(concat!(env!("OUT_DIR"), "/_.rs"));
}
