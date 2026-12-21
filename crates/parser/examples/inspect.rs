//! Prints what is inside a demo. I use it to look at the format.
//!
//! cargo run --release --example inspect -- match.dem

use demo_parser::frame::FrameReader;
use demo_parser::proto::EDemoCommands;
use demo_parser::{DemoParser, DemoState, GameEvent, Visitor};
use std::collections::BTreeMap;

#[derive(Default)]
struct Counter {
    events: BTreeMap<String, usize>,
}

impl Visitor for Counter {
    fn event(&mut self, _: &DemoState, event: &GameEvent) {
        *self.events.entry(event.name().to_string()).or_default() += 1;
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let path = std::env::args().nth(1).ok_or("usage: inspect <demo>")?;
    let data = std::fs::read(path)?;

    let mut commands: BTreeMap<i32, (usize, usize)> = BTreeMap::new();
    for frame in FrameReader::new(&data)? {
        let frame = frame?;
        let entry = commands.entry(frame.command).or_default();
        entry.0 += 1;
        entry.1 += frame.raw_len();
    }
    for (id, (count, bytes)) in commands {
        let name = EDemoCommands::try_from(id).map_or("?", |c| c.as_str_name());
        println!("{name:20} {count:8} frames {bytes:12} bytes");
    }

    let start = std::time::Instant::now();
    let mut parser = DemoParser::new(&data)?;
    let mut counter = Counter::default();
    let result = parser.run(&mut counter);
    let state = parser.state();
    println!(
        "{} classes, {} players, {} packets, last tick {}, {:.2?}",
        state.classes.len(),
        state.players.len(),
        state.packets,
        state.tick,
        start.elapsed()
    );
    println!("{:?}", counter.events);
    result?;
    Ok(())
}
