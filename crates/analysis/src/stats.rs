//! Numbers per player: opening duels, trades, KAST, ADR, clutches.

use crate::model::*;
use crate::weapon::Grenade;
use serde::Serialize;

/// A kill counts as a trade if it comes at most this long after the teammate
/// died. 5 seconds is what most stat sites use.
pub const TRADE_SECONDS: f32 = 5.0;

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Stats {
    pub rounds: u32,
    pub rounds_won: u32,
    pub kills: u32,
    pub deaths: u32,
    pub assists: u32,
    pub flash_assists: u32,
    pub headshots: u32,
    pub damage: i32,
    pub utility_damage: i32,
    /// First kill of the round.
    pub opening_kills: u32,
    /// First death of the round.
    pub opening_deaths: u32,
    /// Rounds that were won after this player got the first kill.
    pub opening_kills_won: u32,
    /// Killed someone who had just killed a teammate.
    pub trade_kills: u32,
    /// Died, and a teammate killed the killer in time.
    pub traded_deaths: u32,
    /// Rounds with a kill, an assist, survival or a traded death.
    pub kast_rounds: u32,
    /// Rounds with 2, 3, 4 and 5 kills.
    pub multi_kills: [u32; 4],
    pub clutches_won: u32,
    pub clutches_lost: u32,
}

impl Stats {
    fn per_round(&self, value: f32) -> f32 {
        if self.rounds == 0 {
            0.0
        } else {
            value / self.rounds as f32
        }
    }

    pub fn adr(&self) -> f32 {
        self.per_round(self.damage as f32)
    }

    /// Share of rounds, 0 to 1.
    pub fn kast(&self) -> f32 {
        self.per_round(self.kast_rounds as f32)
    }

    pub fn headshot_rate(&self) -> f32 {
        self.headshots as f32 / self.kills.max(1) as f32
    }

    pub fn add(&mut self, o: &Stats) {
        self.rounds += o.rounds;
        self.rounds_won += o.rounds_won;
        self.kills += o.kills;
        self.deaths += o.deaths;
        self.assists += o.assists;
        self.flash_assists += o.flash_assists;
        self.headshots += o.headshots;
        self.damage += o.damage;
        self.utility_damage += o.utility_damage;
        self.opening_kills += o.opening_kills;
        self.opening_deaths += o.opening_deaths;
        self.opening_kills_won += o.opening_kills_won;
        self.trade_kills += o.trade_kills;
        self.traded_deaths += o.traded_deaths;
        self.kast_rounds += o.kast_rounds;
        for (a, b) in self.multi_kills.iter_mut().zip(o.multi_kills) {
            *a += b;
        }
        self.clutches_won += o.clutches_won;
        self.clutches_lost += o.clutches_lost;
    }
}

/// One player against `against` enemies with no teammate left.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Clutch {
    pub round: usize,
    pub player: PlayerId,
    /// When the last teammate died.
    pub tick: i32,
    pub against: usize,
    pub won: bool,
}

/// The kill that avenged kill number `index`, if there was one in time.
pub fn trade_of(m: &Match, index: usize) -> Option<usize> {
    let death = &m.kills[index];
    let killer = death.attacker.filter(|_| !death.friendly)?;
    let latest = death.tick + m.ticks_in(TRADE_SECONDS);
    m.kills
        .iter()
        .enumerate()
        .skip(index + 1)
        .take_while(|(_, k)| k.tick <= latest && k.round == death.round)
        // `friendly` also covers the killer falling to their death and so on.
        .find(|(_, k)| k.victim == killer && k.attacker.is_some() && !k.friendly)
        .map(|(i, _)| i)
}

/// The first kill of a round. Team kills don't count as a duel.
pub fn opening_kill(m: &Match, round: usize) -> Option<&Kill> {
    m.kills.iter().find(|k| k.round == round && k.attacker.is_some() && !k.friendly)
}

/// True if the player was alive when the freeze time ended.
pub fn played(m: &Match, round: usize, player: PlayerId) -> bool {
    let r = &m.rounds[round];
    r.side(player).is_some() && !m.span(player, r.freeze_end_tick, r.freeze_end_tick + 2).is_empty()
}

pub fn clutches(m: &Match) -> Vec<Clutch> {
    let mut out = Vec::new();
    for (index, round) in m.rounds.iter().enumerate() {
        let mut alive = [Side::T, Side::Ct]
            .map(|s| round.team(s).filter(|&p| played(m, index, p)).collect::<Vec<_>>());
        let mut found = [false; 2];
        let deaths: Vec<&Kill> =
            m.kills.iter().filter(|k| k.round == index && k.tick <= round.end_tick).collect();
        // Deaths in the same tick belong together. If the last two of a team die
        // at once, nobody was in a clutch.
        for group in deaths.chunk_by(|a, b| a.tick == b.tick) {
            for side in &mut alive {
                side.retain(|p| group.iter().all(|k| k.victim != *p));
            }
            for (i, side) in [Side::T, Side::Ct].into_iter().enumerate() {
                if let ([player], enemies @ 1..) = (alive[i].as_slice(), alive[1 - i].len()) {
                    if !std::mem::replace(&mut found[i], true) {
                        out.push(Clutch {
                            round: index,
                            player: *player,
                            tick: group[0].tick,
                            against: enemies,
                            won: round.winner == Some(side),
                        });
                    }
                }
            }
        }
    }
    out
}

/// Damage from an explosion or from fire. A grenade that hits someone before it
/// goes off does 1 or 2 damage too, but the game does not count that.
pub fn is_utility_damage(m: &Match, d: &Damage) -> bool {
    match d.weapon.as_str() {
        "inferno" => true,
        "hegrenade" => m.grenades.iter().any(|g| {
            g.kind == Grenade::He && Some(g.player) == d.attacker && g.effect_tick == Some(d.tick)
        }),
        _ => false,
    }
}

/// The event can name a teammate of the victim as the assister, if they hurt the
/// victim earlier. The game gives no assist for that.
pub fn is_assist(m: &Match, k: &Kill, player: PlayerId) -> bool {
    let round = &m.rounds[k.round];
    k.assister == Some(player) && round.side(player) != round.side(k.victim)
}

/// Stats of every player, for the rounds that `include` picks.
pub fn compute(m: &Match, include: impl Fn(&Round, Side) -> bool) -> Vec<Stats> {
    let mut all = vec![Stats::default(); m.players.len()];
    let clutches = clutches(m);

    for (index, round) in m.rounds.iter().enumerate() {
        let opening = opening_kill(m, index);
        for (player, stats) in all.iter_mut().enumerate() {
            let Some(side) = round.side(player) else { continue };
            if !include(round, side) || !played(m, index, player) {
                continue;
            }
            let me = Some(player);
            let won = round.winner == Some(side);
            let mut s = Stats { rounds: 1, rounds_won: won.into(), ..Default::default() };
            let mut survived = true;

            for (i, k) in m.kills.iter().enumerate().filter(|(_, k)| k.round == index) {
                if k.attacker == me && !k.friendly {
                    s.kills += 1;
                    s.headshots += u32::from(k.headshot);
                    let is_trade = m.kills[..i]
                        .iter()
                        .enumerate()
                        .any(|(j, d)| d.round == index && trade_of(m, j) == Some(i));
                    s.trade_kills += u32::from(is_trade);
                }
                if is_assist(m, k, player) {
                    s.assists += 1;
                    s.flash_assists += u32::from(k.flash_assist);
                }
                if k.victim == player {
                    s.deaths += 1;
                    survived &= k.tick > round.end_tick;
                    s.traded_deaths += u32::from(trade_of(m, i).is_some());
                }
            }
            for d in m.damage.iter().filter(|d| d.round == index && d.attacker == me && !d.friendly)
            {
                s.damage += d.health;
                if is_utility_damage(m, d) {
                    s.utility_damage += d.health;
                }
            }
            if let Some(k) = opening {
                s.opening_kills += u32::from(k.attacker == me);
                s.opening_kills_won += u32::from(k.attacker == me && won);
                s.opening_deaths += u32::from(k.victim == player);
            }
            let kast = s.kills > 0 || s.assists > 0 || survived || s.traded_deaths > 0;
            s.kast_rounds = kast.into();
            if s.kills >= 2 {
                s.multi_kills[(s.kills.min(5) - 2) as usize] = 1;
            }
            for c in clutches.iter().filter(|c| c.round == index && c.player == player) {
                s.clutches_won += u32::from(c.won);
                s.clutches_lost += u32::from(!c.won);
            }
            stats.add(&s);
        }
    }
    all
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::Builder;
    use Side::{Ct, T};

    /// Players 0 and 1 are T, 2 and 3 are CT.
    fn two_v_two() -> Builder {
        Builder::new(&[T, T, Ct, Ct])
    }

    fn all(m: &Match) -> Vec<Stats> {
        compute(m, |_, _| true)
    }

    #[test]
    fn a_fast_revenge_kill_is_a_trade() {
        let mut b = two_v_two();
        b.round(Ct);
        b.kill(1.0, 2, 0).kill(5.9, 1, 2);
        let m = b.build();
        assert_eq!(trade_of(&m, 0), Some(1));
        let s = all(&m);
        assert_eq!((s[1].trade_kills, s[0].traded_deaths), (1, 1));
        // Player 0 did nothing but was traded, so the round counts for KAST.
        assert_eq!(s[0].kast_rounds, 1);
    }

    #[test]
    fn a_slow_revenge_kill_is_not_a_trade() {
        let mut b = two_v_two();
        b.round(Ct);
        b.kill(1.0, 2, 0).kill(6.1, 1, 2);
        let m = b.build();
        assert_eq!(trade_of(&m, 0), None);
        assert_eq!(all(&m)[0].kast_rounds, 0);
    }

    #[test]
    fn trades_do_not_cross_rounds() {
        let mut b = two_v_two();
        b.round(Ct);
        b.kill(Builder::ROUND_SECONDS - 0.5, 2, 0);
        b.round(Ct);
        b.kill(0.5, 1, 2);
        assert_eq!(trade_of(&b.build(), 0), None);
    }

    #[test]
    fn team_kills_count_for_nothing_good() {
        let mut b = two_v_two();
        b.round(Ct);
        b.kill(1.0, 0, 1).kill(2.0, 2, 0);
        let m = b.build();
        let s = all(&m);
        assert_eq!((s[0].kills, s[0].opening_kills), (0, 0));
        assert_eq!((s[2].opening_kills, s[0].opening_deaths), (1, 1));
        assert_eq!(s[2].trade_kills, 0);
    }

    #[test]
    fn clutch_is_counted_from_the_last_teammate_dying() {
        let mut b = two_v_two();
        b.round(T);
        b.kill(1.0, 2, 0).kill(2.0, 1, 2).kill(3.0, 1, 3);
        let c = clutches(&b.build());
        // Player 1 was alone against two and won. Player 3 was alone against
        // one after player 2 died, and lost.
        let short: Vec<_> = c.iter().map(|c| (c.player, c.against, c.won)).collect();
        assert_eq!(short, [(1, 2, true), (3, 1, false)]);
    }

    #[test]
    fn adr_and_multi_kills() {
        let mut b = two_v_two();
        b.round(T);
        b.damage(1.0, 0, 2, 100, "ak47").kill(1.0, 0, 2);
        b.damage(2.0, 0, 3, 60, "ak47").damage(2.1, 0, 3, 40, "inferno").kill(2.1, 0, 3);
        b.damage(3.0, 0, 1, 50, "ak47");
        b.round(Ct);
        let s = all(&b.build());
        assert_eq!((s[0].damage, s[0].utility_damage), (200, 40));
        assert_eq!(s[0].adr(), 100.0);
        assert_eq!(s[0].multi_kills, [1, 0, 0, 0]);
        // Alive in the second round without doing anything.
        assert_eq!(s[0].kast(), 1.0);
    }

    #[test]
    fn a_grenade_that_hits_someone_in_the_face_is_not_utility_damage() {
        let mut b = two_v_two();
        b.round(T);
        b.damage(1.0, 0, 2, 1, "hegrenade").damage(1.5, 0, 2, 50, "hegrenade");
        b.grenade(0.5, 0, Grenade::He, Some(1.5));
        assert_eq!(all(&b.build())[0].utility_damage, 50);
    }

    #[test]
    fn no_assist_for_hurting_a_teammate() {
        let mut b = two_v_two();
        b.round(T);
        b.kill(1.0, 0, 2).assist(3);
        b.kill(2.0, 0, 3).assist(1);
        let s = all(&b.build());
        assert_eq!((s[3].assists, s[1].assists), (0, 1));
    }

    #[test]
    fn dying_after_the_round_is_decided_still_counts_as_survived() {
        let mut b = two_v_two();
        b.round(T);
        b.end_at(10.0);
        b.kill(12.0, 0, 2);
        let s = all(&b.build());
        assert_eq!((s[2].deaths, s[2].kast_rounds), (1, 1));
    }

    #[test]
    fn empty_match() {
        assert!(all(&Match::default()).is_empty());
        assert_eq!(Stats::default().adr(), 0.0);
    }
}
