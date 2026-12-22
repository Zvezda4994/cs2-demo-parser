//! Times the steps on real demos.
//!
//! cargo run --release -p demo-analysis --example bench -- a.dem b.dem
//!
//! Every step includes the ones before it. The number is the median of some runs,
//! because the first one is slower and Windows likes to do other things.

use demo_analysis::{review::review, stats};
use demo_parser::frame::FrameReader;
use demo_parser::{DemoParser, Visitor};
use std::hint::black_box;
use std::time::Instant;

const RUNS: usize = 7;

struct Nothing;
impl Visitor for Nothing {}

type AnyResult<T> = Result<T, Box<dyn std::error::Error>>;

fn time(name: &str, bytes: usize, mut f: impl FnMut() -> AnyResult<()>) -> AnyResult<()> {
    let mut seconds = Vec::new();
    for _ in 0..RUNS {
        let start = Instant::now();
        f()?;
        seconds.push(start.elapsed().as_secs_f64());
    }
    seconds.sort_by(f64::total_cmp);
    let median = seconds[RUNS / 2];
    println!(
        "  {name:22} {:7.0} ms  ({:.0} to {:.0})  {:6.0} MB/s",
        median * 1000.0,
        seconds[0] * 1000.0,
        seconds[RUNS - 1] * 1000.0,
        bytes as f64 / 1e6 / median
    );
    Ok(())
}

fn main() -> AnyResult<()> {
    for (i, path) in std::env::args().skip(1).enumerate() {
        let data = std::fs::read(path)?;
        println!("demo {}: {:.0} MB", i + 1, data.len() as f64 / 1e6);
        time("frames, decompression", data.len(), || {
            for frame in FrameReader::new(&data)? {
                black_box(frame?.body()?);
            }
            Ok(())
        })?;
        time("entities and events", data.len(), || Ok(DemoParser::new(&data)?.run(&mut Nothing)?))?;
        time("match", data.len(), || {
            black_box(demo_analysis::load(&data)?);
            Ok(())
        })?;
        time("stats, everyone's review", data.len(), || {
            let (m, _) = demo_analysis::load(&data)?;
            black_box(stats::compute(&m, |_, _| true));
            for p in 0..m.players.len() {
                black_box(review(&m, p));
            }
            Ok(())
        })?;
    }
    Ok(())
}
