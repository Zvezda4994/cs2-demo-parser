//! How a player uses utility and where they stand.
//!
//! Everything in `Usage` is a sum, so that matches can be added up. The rates are
//! methods.

use crate::model::*;
use crate::review::rules::FAR;
use crate::stats::played;
use crate::weapon::Grenade;
use serde::Serialize;
use std::collections::BTreeMap;

/// Blind for less than this hardly matters in a fight.
const REAL_FLASH_SECONDS: f32 = 1.0;
/// Positions change slowly, so a few looks per second are enough.
const SAMPLES_PER_SECOND: f32 = 4.0;
/// Slower than this is standing still.
const STANDING_SPEED: f32 = 10.0;

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Usage {
    pub matches: u32,
    pub rounds: u32,
    /// Deaths in play. Only these count below.
    pub deaths: u32,
    /// The others: in the freeze time or after the round was decided.
    pub deaths_out_of_play: u32,

    /// Thrown, in the order of `Grenade::ALL`: flash, smoke, HE, fire, decoy.
    pub thrown: [u32; 5],
    /// Grenades carried when dying, and what they cost.
    pub lost_grenades: u32,
    pub lost_value: u32,
    /// Every enemy hit by a flash, however short. The game has a counter for this
    /// too. It is a bit lower, and I didn't find out what it leaves out.
    pub enemies_flashed: u32,
    /// Only those who were blind for at least a second.
    pub enemies_really_flashed: u32,
    pub enemy_blind_seconds: f32,
    /// Teammates and myself, also for at least a second.
    pub friends_flashed: u32,
    /// Enemies killed by my team while they were blind from my flash.
    pub flash_kills: u32,
    pub he_damage: u32,
    pub fire_damage: u32,

    /// Between the end of the freeze time and the end of the round.
    pub seconds_alive: f32,
    pub samples: u32,
    /// Samples with a living teammate, for the two below.
    pub samples_in_team: u32,
    pub sum_nearest_teammate: f32,
    pub samples_far: u32,
    pub samples_standing: u32,
    pub places: BTreeMap<String, Place>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize)]
pub struct Place {
    pub seconds: f32,
    pub kills: u32,
    pub deaths: u32,
}

/// One line of the comparison between a player and the others.
pub struct Line {
    pub name: &'static str,
    pub digits: usize,
    pub value: fn(&Usage) -> f32,
}

const fn line(name: &'static str, digits: usize, value: fn(&Usage) -> f32) -> Line {
    Line { name, digits, value }
}

pub const TABLE: [Line; 11] = [
    line("grenades thrown per round", 2, Usage::thrown_per_round),
    line("enemies blind for 1 s or more, per flash", 2, Usage::enemies_per_flash),
    line("own team blind for 1 s or more, per flash", 2, Usage::friends_per_flash),
    line("kills on enemies blind from it, per flash", 2, Usage::kills_per_flash),
    line("damage per HE", 1, Usage::damage_per_he),
    line("damage per molotov", 1, Usage::damage_per_fire),
    line("value of grenades lost per death ($)", 0, Usage::lost_value_per_death),
    line("seconds alive per round", 1, Usage::seconds_per_round),
    line("distance to nearest teammate, while one is alive", 0, Usage::nearest_teammate),
    line("  over 1000 units, % of that time", 0, |u| u.far_share() * 100.0),
    line("standing still, % of the time alive", 0, |u| u.standing_share() * 100.0),
];

impl Usage {
    /// What the lines of `TABLE` are divided by.
    pub fn basis(&self) -> String {
        let [flash, smoke, he, fire, decoy] = self.thrown;
        format!(
            "{} rounds, {} deaths in play (left out: {} before or after); \
             thrown: {flash} flashes, {smoke} smokes, {he} HEs, {fire} molotovs, {decoy} decoys",
            self.rounds, self.deaths, self.deaths_out_of_play
        )
    }
}

fn ratio(a: f32, b: f32) -> f32 {
    if b > 0.0 {
        a / b
    } else {
        0.0
    }
}

impl Usage {
    pub fn thrown_per_round(&self) -> f32 {
        ratio(self.thrown.iter().sum::<u32>() as f32, self.rounds as f32)
    }

    pub fn lost_value_per_death(&self) -> f32 {
        ratio(self.lost_value as f32, self.deaths as f32)
    }

    fn per(&self, amount: f32, kind: Grenade) -> f32 {
        let at = Grenade::ALL.iter().position(|&g| g == kind).unwrap_or(0);
        ratio(amount, self.thrown[at] as f32)
    }

    pub fn enemies_per_flash(&self) -> f32 {
        self.per(self.enemies_really_flashed as f32, Grenade::Flash)
    }

    pub fn friends_per_flash(&self) -> f32 {
        self.per(self.friends_flashed as f32, Grenade::Flash)
    }

    pub fn kills_per_flash(&self) -> f32 {
        self.per(self.flash_kills as f32, Grenade::Flash)
    }

    pub fn damage_per_he(&self) -> f32 {
        self.per(self.he_damage as f32, Grenade::He)
    }

    pub fn damage_per_fire(&self) -> f32 {
        self.per(self.fire_damage as f32, Grenade::Fire)
    }

    pub fn seconds_per_round(&self) -> f32 {
        ratio(self.seconds_alive, self.rounds as f32)
    }

    pub fn nearest_teammate(&self) -> f32 {
        ratio(self.sum_nearest_teammate, self.samples_in_team as f32)
    }

    pub fn far_share(&self) -> f32 {
        ratio(self.samples_far as f32, self.samples_in_team as f32)
    }

    pub fn standing_share(&self) -> f32 {
        ratio(self.samples_standing as f32, self.samples as f32)
    }

    /// The places with the most kills and deaths first.
    pub fn busiest_places(&self) -> Vec<(&str, Place)> {
        let mut places: Vec<_> = self.places.iter().map(|(n, p)| (n.as_str(), *p)).collect();
        places.sort_by(|(_, a), (_, b)| {
            (b.kills + b.deaths).cmp(&(a.kills + a.deaths)).then(b.seconds.total_cmp(&a.seconds))
        });
        places
    }

    pub fn add(&mut self, other: &Usage) {
        self.matches += other.matches;
        self.rounds += other.rounds;
        self.deaths += other.deaths;
        self.deaths_out_of_play += other.deaths_out_of_play;
        for (a, b) in self.thrown.iter_mut().zip(other.thrown) {
            *a += b;
        }
        self.lost_grenades += other.lost_grenades;
        self.lost_value += other.lost_value;
        self.enemies_flashed += other.enemies_flashed;
        self.enemies_really_flashed += other.enemies_really_flashed;
        self.enemy_blind_seconds += other.enemy_blind_seconds;
        self.friends_flashed += other.friends_flashed;
        self.flash_kills += other.flash_kills;
        self.he_damage += other.he_damage;
        self.fire_damage += other.fire_damage;
        self.seconds_alive += other.seconds_alive;
        self.samples += other.samples;
        self.samples_in_team += other.samples_in_team;
        self.sum_nearest_teammate += other.sum_nearest_teammate;
        self.samples_far += other.samples_far;
        self.samples_standing += other.samples_standing;
        for (name, p) in &other.places {
            let place = self.places.entry(name.clone()).or_default();
            place.seconds += p.seconds;
            place.kills += p.kills;
            place.deaths += p.deaths;
        }
    }
}

/// Only rounds count that the player played, as in `stats`, and where `include` says
/// yes for the round and the player's side.
pub fn compute(m: &Match, player: PlayerId, include: impl Fn(&Round, Side) -> bool) -> Usage {
    let mut u = Usage { matches: 1, ..Default::default() };
    let counts: Vec<bool> = (0..m.rounds.len())
        .map(|i| {
            played(m, i, player)
                && m.rounds[i].side(player).is_some_and(|s| include(&m.rounds[i], s))
        })
        .collect();
    let in_time = |round: usize, tick: i32| counts[round] && m.rounds[round].in_play(tick);

    for (r, _) in m.rounds.iter().zip(&counts).filter(|(_, c)| **c) {
        u.rounds += 1;
        positions(m, r, player, &mut u);
    }
    for g in m.grenades.iter().filter(|g| g.player == player && counts[g.round]) {
        if let Some(at) = Grenade::ALL.iter().position(|&k| k == g.kind) {
            u.thrown[at] += 1;
        }
    }
    for b in m.blinds.iter().filter(|b| b.attacker == Some(player) && counts[b.round]) {
        // Dead players are flashed too.
        if m.at(b.victim, b.tick).is_none() {
            continue;
        }
        let real = b.seconds >= REAL_FLASH_SECONDS;
        if b.friendly {
            u.friends_flashed += u32::from(real);
            continue;
        }
        u.enemies_flashed += 1;
        u.enemies_really_flashed += u32::from(real);
        u.enemy_blind_seconds += b.seconds;
        // In a damaged file the flash can last longer than there are ticks.
        let until = b.tick.saturating_add(m.ticks_in(b.seconds));
        let killed = m
            .kills
            .iter()
            .any(|k| k.victim == b.victim && !k.friendly && (b.tick..=until).contains(&k.tick));
        u.flash_kills += u32::from(killed);
    }
    for d in m.damage.iter().filter(|d| d.attacker == Some(player) && !d.friendly) {
        if counts[d.round] {
            match d.weapon.as_str() {
                "hegrenade" => u.he_damage += d.health as u32,
                "inferno" | "molotov" | "incgrenade" => u.fire_damage += d.health as u32,
                _ => {}
            }
        }
    }
    u.deaths_out_of_play = m
        .kills
        .iter()
        .filter(|k| k.victim == player && !in_time(k.round, k.tick))
        .filter(|k| m.rounds[k.round].side(player).is_some_and(|s| include(&m.rounds[k.round], s)))
        .count() as u32;
    for k in m.kills.iter().filter(|k| in_time(k.round, k.tick)) {
        if k.victim == player {
            u.deaths += 1;
            let side = m.rounds[k.round].side(player);
            let (Some(t), Some(side)) = (m.before(player, k.tick), side) else { continue };
            for (kind, n) in t.grenades() {
                u.lost_grenades += u32::from(n);
                u.lost_value += u32::from(n) * kind.price(side) as u32;
            }
            u.places.entry(m.place(t).to_string()).or_default().deaths += 1;
        } else if k.attacker == Some(player) && !k.friendly {
            // Where I was, not where the enemy was.
            let Some(t) = m.before(player, k.tick + 1) else { continue };
            u.places.entry(m.place(t).to_string()).or_default().kills += 1;
        }
    }
    u
}

fn positions(m: &Match, round: &Round, player: PlayerId, u: &mut Usage) {
    let Some(side) = round.side(player) else { return };
    let rows = m.span(player, round.freeze_end_tick, round.end_tick + 1);
    u.seconds_alive += m.seconds(rows.len() as i32);
    let step = (m.tick_rate / SAMPLES_PER_SECOND).max(1.0) as usize;
    for t in rows.iter().step_by(step) {
        u.samples += 1;
        u.samples_standing += u32::from(t.speed() < STANDING_SPEED);
        u.places.entry(m.place(t).to_string()).or_default().seconds += m.seconds(step as i32);
        let nearest = round
            .team(side)
            .filter(|&p| p != player)
            .filter_map(|p| Some(distance(m.at(p, t.tick)?.pos, t.pos)))
            .min_by(f32::total_cmp);
        if let Some(nearest) = nearest {
            u.samples_in_team += 1;
            u.sum_nearest_teammate += nearest;
            u.samples_far += u32::from(nearest > FAR);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::Builder;
    use Side::{Ct, T};

    fn blind(b: &mut Builder, seconds: f32, victim: PlayerId, length: f32, friendly: bool) {
        b.m.blinds.push(Blind {
            tick: b.tick(seconds),
            round: 0,
            attacker: Some(0),
            victim,
            seconds: length,
            friendly,
        });
    }

    #[test]
    fn flashes() {
        let mut b = Builder::new(&[T, T, Ct, Ct]);
        b.round(T).grenade(5.0, 0, Grenade::Flash, Some(6.0));
        b.grenade(9.0, 0, Grenade::Flash, Some(10.0)).kill(8.0, 1, 2);
        blind(&mut b, 6.0, 2, 3.0, false);
        blind(&mut b, 6.0, 3, 0.4, false);
        blind(&mut b, 6.0, 1, 1.5, true);
        // Player 2 is dead by now.
        blind(&mut b, 10.0, 2, 3.0, false);
        let u = compute(&b.build(), 0, |_, _| true);
        assert_eq!(
            (u.thrown, u.enemies_flashed, u.enemies_really_flashed),
            ([2, 0, 0, 0, 0], 2, 1)
        );
        assert_eq!((u.friends_flashed, u.flash_kills), (1, 1));
        assert_eq!(u.enemies_per_flash(), 0.5);
    }

    /// The fuzz test in CI found this one: the end of the flash was too big for a tick.
    #[test]
    fn impossible_flash_length() {
        let mut b = Builder::new(&[T, T, Ct, Ct]);
        b.round(T).kill(8.0, 1, 2);
        blind(&mut b, 6.0, 2, 1e30, false);
        assert_eq!(compute(&b.build(), 0, |_, _| true).flash_kills, 1);
    }

    #[test]
    fn damage_and_lost_grenades() {
        let mut b = Builder::new(&[T, T, Ct, Ct]);
        b.round(Ct).grenade(5.0, 0, Grenade::He, Some(6.0));
        b.damage(6.0, 0, 2, 40, "hegrenade").damage(7.0, 0, 2, 10, "inferno");
        // Not utility, and hitting a teammate is no achievement.
        b.damage(8.0, 0, 3, 90, "ak47").damage(8.0, 0, 1, 30, "hegrenade");
        b.kill(30.0, 2, 0);
        let u = compute(&b.build_with(|_, t| t.utility = [1, 1, 0, 0, 0]), 0, |_, _| true);
        assert_eq!((u.he_damage, u.fire_damage, u.damage_per_he()), (40, 10, 40.0));
        // A flash for 200 and a smoke for 300.
        assert_eq!((u.lost_grenades, u.lost_value), (2, 500));
    }

    #[test]
    fn where_a_player_stands() {
        let mut b = Builder::new(&[T, T, Ct]);
        b.round(Ct).kill(20.0, 0, 2).kill(40.0, 2, 0);
        b.m.places.push("Ramp".into());
        // 500 units from the teammate for 10 seconds, then 2000.
        let m = b.build_with(|p, t| {
            if p == 0 {
                t.pos[0] = if t.tick < 640 { 500.0 } else { 2000.0 };
                t.place = u16::from(t.tick >= 640);
            }
        });
        let u = compute(&m, 0, |_, _| true);
        assert_eq!((u.seconds_alive, u.samples), (40.0, 160));
        assert_eq!((u.far_share(), u.nearest_teammate()), (0.75, 1625.0));
        assert_eq!(u.places["Ramp"], Place { seconds: 30.0, kills: 1, deaths: 1 });

        let mut twice = u.clone();
        twice.add(&u);
        assert_eq!((twice.matches, twice.seconds_alive, twice.far_share()), (2, 80.0, 0.75));
        // The side filter.
        assert_eq!(compute(&m, 0, |_, side| side == Ct).rounds, 0);
    }
}
