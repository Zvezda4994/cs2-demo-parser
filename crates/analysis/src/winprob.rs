//! How likely a team is to win the round, given who is still alive.
//!
//! I use this to say how much a death cost. The model has two numbers:
//!
//! ```text
//! odds of T = (T alive / CT alive) ^ STRENGTH  * (PLANT if the bomb is planted)
//! ```
//!
//! They are fitted with `cargo run --release --example fit_win_model` on my
//! development demos. It knows nothing about positions, money or time left, so it
//! is only good for comparing deaths with each other.

use crate::math::powf;
use crate::model::*;
use crate::stats::played;

const STRENGTH: f32 = 3.6;
const PLANT: f32 = 1.2;

/// Chance that T wins.
pub fn t_wins(t: usize, ct: usize, planted: bool) -> f32 {
    t_wins_with(t, ct, planted, STRENGTH, PLANT)
}

pub fn t_wins_with(t: usize, ct: usize, planted: bool, strength: f32, plant: f32) -> f32 {
    match (t, ct) {
        (0, 0) => 0.5,
        // With the bomb down, T can win without anyone left. How often is not
        // something my few demos can tell, so this is the plant factor against
        // the usual number of CTs.
        (0, _) if planted => plant / (plant + 3.0 * powf(ct as f32, strength)),
        (0, _) => 0.0,
        (_, 0) => 1.0,
        _ => {
            let odds = powf(t as f32 / ct as f32, strength) * if planted { plant } else { 1.0 };
            odds / (1.0 + odds)
        }
    }
}

/// How much the chance of `side` changes when `lost` of its players and
/// `traded` enemies are gone. Positive means it got worse.
pub fn cost(own: usize, enemies: usize, side: Side, planted: bool, traded: bool) -> f32 {
    let chance = |own: usize, enemies: usize| match side {
        Side::T => t_wins(own, enemies, planted),
        Side::Ct => 1.0 - t_wins(enemies, own, planted),
    };
    let after = chance(own.saturating_sub(1), enemies.saturating_sub(usize::from(traded)));
    chance(own, enemies) - after
}

/// Living players of a round at a tick, as (T, CT). Everyone who dies in the
/// tick itself still counts as alive, and so does everyone who left in the freeze
/// time but was back when it ended.
pub fn alive_at(m: &Match, round: usize, tick: i32) -> (usize, usize) {
    let r = &m.rounds[round];
    let count = |side| {
        r.team(side)
            .filter(|&p| played(m, round, p))
            .filter(|&p| {
                !m.kills.iter().any(|k| {
                    k.victim == p && k.round == round && k.tick < tick && r.in_play(k.tick)
                })
            })
            .count()
    };
    (count(Side::T), count(Side::Ct))
}

/// One situation in a round and who won in the end.
#[derive(Debug, Clone, Copy)]
pub struct Situation {
    pub t: usize,
    pub ct: usize,
    pub planted: bool,
    pub t_won: bool,
}

/// All situations of a match: the start of each round and after every death.
pub fn situations(m: &Match) -> Vec<Situation> {
    let mut out = Vec::new();
    for (i, r) in m.rounds.iter().enumerate() {
        let Some(winner) = r.winner else { continue };
        let deaths =
            m.kills.iter().filter(|k| k.round == i && k.tick < r.end_tick && r.in_play(k.tick));
        let mut ticks: Vec<i32> = deaths.map(|k| k.tick + 1).collect();
        ticks.push(r.freeze_end_tick + 1);
        ticks.extend(r.plant.map(|p| p.tick + 1));
        ticks.sort_unstable();
        ticks.dedup();
        for tick in ticks {
            let (t, ct) = alive_at(m, i, tick);
            let planted = r.plant.is_some_and(|p| p.tick < tick);
            if t > 0 && ct > 0 {
                out.push(Situation { t, ct, planted, t_won: winner == Side::T });
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::Builder;

    #[test]
    fn model_makes_sense() {
        assert_eq!(t_wins(5, 5, false), 0.5);
        assert!(t_wins(5, 4, false) > 0.6);
        assert!(t_wins(4, 5, false) < 0.4);
        assert!(t_wins(3, 3, true) > t_wins(3, 3, false));
        assert_eq!(t_wins(0, 2, false), 0.0);
        assert_eq!(t_wins(2, 0, false), 1.0);
        for t in 0..=5 {
            for ct in 0..=5 {
                assert!((0.0..=1.0).contains(&t_wins(t, ct, true)));
            }
        }
    }

    #[test]
    fn back_before_the_round_started() {
        let mut b = Builder::new(&[Side::T, Side::T, Side::Ct]);
        b.round(Side::T).kill(10.0, 2, 0).kill(20.0, 2, 1);
        b.m.kills[0].tick = b.m.rounds[0].freeze_end_tick - 100;
        let m = b.build_with(|_, _| {});
        let (first, later) = (m.rounds[0].freeze_end_tick + 1, m.kills[1].tick + 1);
        // The builder stops the records of player 0 at the death, so put them back.
        let mut m = m;
        m.ticks[0] = m.ticks[2].clone();
        assert_eq!(alive_at(&m, 0, first), (2, 1));
        assert_eq!(alive_at(&m, 0, later), (1, 1));
        assert_eq!(situations(&m).len(), 2);
    }

    #[test]
    fn a_traded_death_costs_less() {
        let alone = cost(5, 5, Side::T, false, false);
        let traded = cost(5, 5, Side::T, false, true);
        assert!(alone > 0.1);
        assert!(traded.abs() < 0.001);
        // Both sides are treated the same without a bomb.
        assert!((alone - cost(5, 5, Side::Ct, false, false)).abs() < 1e-6);
    }
}
