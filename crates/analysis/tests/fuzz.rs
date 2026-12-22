//! Broken files must give an error, never a panic, an endless loop or gigabytes
//! of memory.
//!
//! A normal test run tries a few hundred files. For more, or to start from a real
//! demo:
//!
//! ```text
//! FUZZ_RUNS=50000 FUZZ_DEMO=match.dem cargo test --release -p demo-analysis --test fuzz
//! ```
#![allow(clippy::unwrap_used, clippy::panic)]

use cap::Cap;
use demo_analysis::heatmap::{Heatmap, What};
use demo_analysis::review::{rank, review};
use demo_analysis::usage;
use demo_analysis::{stats, winprob};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};
use test_demo::fuzz::{damage, noise, Parts, Rng};

/// Counts the memory in use, and makes the program stop at 4 GB.
#[global_allocator]
static MEMORY: Cap<std::alloc::System> = Cap::new(std::alloc::System, 4 << 30);

const THREADS: u64 = 4;

fn number(name: &str, default: u64) -> u64 {
    std::env::var(name).ok().and_then(|v| v.parse().ok()).unwrap_or(default)
}

/// Everything the program does with a file.
fn use_file(data: &[u8]) -> bool {
    let Ok((m, error)) = demo_analysis::load(data) else { return false };
    let all = stats::compute(&m, |_, _| true);
    all.iter().for_each(|s| {
        let _ = (s.adr(), s.kast(), s.headshot_rate());
    });
    winprob::situations(&m);
    for p in 0..m.players.len() {
        usage::compute(&m, p, |_, _| true);
        for what in [What::Time, What::Kills, What::Deaths, What::Utility] {
            let mut map = Heatmap::default();
            map.add(&m, p, what, None);
            map.svg("fuzz");
        }
    }
    let reviews: Vec<_> = (0..m.players.len()).map(|p| review(&m, p)).collect();
    if let Some((mine, others)) = reviews.split_first() {
        rank(std::slice::from_ref(mine), others);
    }
    error.is_none()
}

/// Runs many broken files on some threads. `make` gets a seed. Prints the seed of
/// the first file that causes trouble.
fn fuzz(name: &str, runs: u64, make: impl Fn(u64) -> Vec<u8> + Sync) {
    let start = number("FUZZ_SEED", 0);
    let (next, fine) = (AtomicU64::new(start), AtomicU64::new(0));
    let slowest = std::sync::Mutex::new((Duration::ZERO, 0));
    std::thread::scope(|scope| {
        for _ in 0..THREADS {
            scope.spawn(|| loop {
                let seed = next.fetch_add(1, Ordering::Relaxed);
                if seed >= start + runs {
                    return;
                }
                let data = make(seed);
                let began = Instant::now();
                match catch_unwind(AssertUnwindSafe(|| use_file(&data))) {
                    Ok(ok) => fine.fetch_add(ok.into(), Ordering::Relaxed),
                    Err(_) => panic!("{name}: panic with seed {seed}, {} bytes", data.len()),
                };
                let mut slowest = slowest.lock().unwrap();
                *slowest = (*slowest).max((began.elapsed(), seed));
            });
        }
    });
    let (time, seed) = *slowest.lock().unwrap();
    println!(
        "{name}: {runs} files, {} without an error, slowest {time:.1?} (seed {seed}), peak {} MB",
        fine.load(Ordering::Relaxed),
        MEMORY.max_allocated() >> 20
    );
    assert!(time < Duration::from_secs(20), "{name}: seed {seed} took {time:?}");
}

#[test]
fn damage_inside_the_layers() {
    let parts = match std::env::var("FUZZ_DEMO") {
        Ok(path) => {
            let frames = number("FUZZ_FRAMES", 4000) as usize;
            Parts::new(&std::fs::read(path).unwrap(), frames)
        }
        Err(_) => Parts::new(&test_demo::match_file(), usize::MAX),
    };
    fuzz("layers", number("FUZZ_RUNS", 400), |seed| parts.damaged(&mut Rng::new(seed)));
}

#[test]
fn damage_to_the_file() {
    let file = test_demo::match_file();
    fuzz("file", number("FUZZ_RUNS", 400), |seed| {
        let mut data = file.clone();
        damage(&mut data, &mut Rng::new(seed));
        data
    });
}

#[test]
fn noise_after_the_header() {
    let header = test_demo::match_file()[..16].to_vec();
    fuzz("noise", number("FUZZ_RUNS", 400), |seed| {
        let mut rng = Rng::new(seed);
        let size = rng.below(2000);
        [header.clone(), noise(&mut rng, size)].concat()
    });
}

/// Every file that was cut off somewhere, as after a full disk.
#[test]
fn cut_off_anywhere() {
    let file = test_demo::match_file();
    let runs = number("FUZZ_RUNS", 400);
    let step = (file.len() as u64 / runs).max(1);
    fuzz("cut", runs, |i| file[..((i * step) as usize).min(file.len())].to_vec());
}
