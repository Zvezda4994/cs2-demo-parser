//! Finds the two numbers of the win probability model.
//!
//! cargo run --release --example fit_win_model -- a.dem b.dem c.dem

use demo_analysis::winprob::{situations, t_wins_with, Situation};

/// Average surprise of the model. Lower is better, 0.693 is a coin flip.
fn log_loss(all: &[Situation], strength: f32, plant: f32) -> f32 {
    let one = |s: &Situation| {
        let p = t_wins_with(s.t, s.ct, s.planted, strength, plant);
        -(if s.t_won { p } else { 1.0 - p }).max(1e-6).ln()
    };
    all.iter().map(one).sum::<f32>() / all.len() as f32
}

fn fit(all: &[Situation]) -> (f32, f32) {
    let mut best = (f32::MAX, 0.0, 0.0);
    for strength in (1..=60).map(|i| i as f32 * 0.1) {
        for plant in (5..=100).map(|i| i as f32 * 0.1) {
            let loss = log_loss(all, strength, plant);
            if loss < best.0 {
                best = (loss, strength, plant);
            }
        }
    }
    (best.1, best.2)
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut demos = Vec::new();
    for path in std::env::args().skip(1) {
        let (m, _) = demo_analysis::load(&std::fs::read(path)?)?;
        demos.push(situations(&m));
    }
    let all: Vec<Situation> = demos.iter().flatten().copied().collect();
    let (strength, plant) = fit(&all);
    println!("{} situations. strength {strength:.1}, plant {plant:.1}", all.len());
    println!("log loss {:.3}, coin flip 0.693", log_loss(&all, strength, plant));

    // Fit without one demo and test on it, to see if the numbers hold up.
    for i in 0..demos.len() {
        let rest: Vec<Situation> = demos
            .iter()
            .enumerate()
            .filter(|(j, _)| *j != i)
            .flat_map(|(_, d)| d)
            .copied()
            .collect();
        if rest.is_empty() {
            continue;
        }
        let (s, p) = fit(&rest);
        println!(
            "without demo {}: {s:.1} {p:.1}, log loss on it {:.3}",
            i + 1,
            log_loss(&demos[i], s, p)
        );
    }

    println!("situation  seen  T won  model");
    for (t, ct, planted) in [
        (5, 5, false),
        (5, 4, false),
        (4, 5, false),
        (4, 4, false),
        (3, 4, false),
        (4, 3, false),
        (3, 3, true),
        (2, 3, true),
        (1, 2, false),
        (2, 1, false),
    ] {
        let seen: Vec<_> =
            all.iter().filter(|s| (s.t, s.ct, s.planted) == (t, ct, planted)).collect();
        let won = seen.iter().filter(|s| s.t_won).count() as f32 / seen.len().max(1) as f32;
        let bomb = if planted { "+bomb" } else { "" };
        println!(
            "{t}v{ct}{bomb:6} {:5} {won:6.2} {:6.2}",
            seen.len(),
            t_wins_with(t, ct, planted, strength, plant)
        );
    }
    Ok(())
}
