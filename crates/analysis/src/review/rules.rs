//! The rules. Each one is a function from a death (or a round) to a flag, with
//! its limits as constants at the top.
//!
//! Where a limit comes from my data I say so. That data is all deaths of all ten
//! players in my three development demos, 498 of them with a teammate alive.

use super::*;
use crate::stats::TRADE_SECONDS;
use crate::weapon::{Grenade, Kind};

/// Past this distance only 6% (10 of 157) of the deaths in my data were traded. Under
/// 450 units it was 39% (62 of 157), in between 18% (34 of 184).
pub const FAR: f32 = 1000.0;
pub const NEAR: f32 = 450.0;

/// Flash time left at death. Under this the screen is nearly clear again.
pub const FLASHED_SECONDS: f32 = 0.5;
/// How far towards the killer counts as a peek. A player is 32 units wide.
pub const PEEK_UNITS: f32 = 32.0;

/// A shot counts as moving if at least half of its inaccuracy is from movement.
/// 11% of the AK shots in my data are like that (402 of 3731).
pub const MOVING_SHARE: f32 = 0.5;
/// Only shots this close to the death are part of the last duel.
pub const DUEL_SECONDS: f32 = 3.0;
/// Closer than this, movement matters less because the target is so big.
pub const CLOSE_RANGE: f32 = 300.0;

pub const MANY_GRENADES: u32 = 2;
/// Nobody can throw everything in the first seconds.
pub const EARLY_SECONDS: f32 = 20.0;

pub const FULL_BUY: i32 = 3500;
pub const LOW_BUY: i32 = 2000;
/// Rifle, armor and helmet: 2700 + 1000 on T, 2900 + 1000 on CT.
pub const RIFLE_MONEY: i32 = 3900;
pub const KEVLAR: i32 = 650;
/// Everybody has 800 in a pistol round.
pub const PISTOL_ROUND_MONEY: i32 = 1000;

/// Contact with the same enemy, broken off and started again in this time.
pub const REPEEK_SECONDS: f32 = 10.0;
/// Without contact for this long, the player was out of sight. The spotted
/// state only changes every 33 ticks, so it can't be shorter.
pub const BREAK_SECONDS: f32 = 0.6;
/// "Same spot" and "left the spot".
pub const SAME_SPOT: f32 = 100.0;
pub const LEFT_SPOT: f32 = 40.0;
/// "Same angle", in degrees.
pub const SAME_ANGLE: f32 = 20.0;

pub fn check_death(ctx: &DeathContext) -> Vec<Flag> {
    [
        untraded,
        far_from_teammates,
        peeked_while_flashed,
        shot_while_moving,
        unused_utility,
        repeeked,
    ]
    .iter()
    .filter_map(|rule| rule(ctx))
    .collect()
}

fn flag(
    ctx: &DeathContext,
    rule: Rule,
    confidence: Confidence,
    evidence: Vec<Evidence>,
    suggestion: impl Into<String>,
) -> Option<Flag> {
    Some(Flag {
        rule,
        round: ctx.round.number,
        tick: ctx.kill.tick,
        confidence,
        evidence,
        command: goto(ctx.m, ctx.kill.tick),
        suggestion: suggestion.into(),
    })
}

/// The killer was not killed by a teammate within `TRADE_SECONDS`, although at
/// least one teammate was alive.
fn untraded(ctx: &DeathContext) -> Option<Flag> {
    let (killer, killer_state) = ctx.killer?;
    let teammates = ctx.teammates();
    let &(_, nearest) = teammates.first()?;
    if trade_of(ctx.m, ctx.index).is_some() {
        return None;
    }
    let killer_death = ctx
        .m
        .kills
        .iter()
        .skip(ctx.index + 1)
        .find(|k| k.round == ctx.kill.round && k.victim == killer)
        .map(|k| ctx.m.seconds(k.tick - ctx.kill.tick));
    let suggestion = if nearest > FAR {
        "Nobody could trade this. Consider waiting for a teammate before taking the fight, or \
         taking it from a spot with a way out."
    } else if nearest > NEAR {
        "The nearest teammate was in between: at this distance 18% of the deaths in my data were \
         traded (34 of 184). Consider closing the gap first, or waiting until they can swing with you."
    } else {
        "Someone was near enough to trade but didn't. Consider saying that you are about to \
         peek, and peeking when they can swing with you."
    };
    flag(
        ctx,
        Rule::UntradedDeath,
        Confidence::High,
        vec![
            number("teammates alive", teammates.len() as u32),
            number("nearest teammate (units)", nearest),
            number("distance to killer (units)", distance(killer_state.pos, ctx.me.pos)),
            match killer_death {
                Some(s) => number("killer died after (s)", s),
                None => text("killer died after (s)", "survived the round"),
            },
            number("trade window (s)", TRADE_SECONDS),
        ],
        suggestion,
    )
}

/// The nearest living teammate was more than `FAR` away.
fn far_from_teammates(ctx: &DeathContext) -> Option<Flag> {
    ctx.killer?;
    let teammates = ctx.teammates();
    let &(who, nearest) = teammates.first()?;
    if nearest <= FAR {
        return None;
    }
    let confidence = match ctx.side {
        Side::T => Confidence::Medium,
        Side::Ct => Confidence::Low,
    };
    let their_place = ctx.m.at(who, ctx.me.tick).map_or("", |t| ctx.m.place(t));
    flag(
        ctx,
        Rule::FarFromTeammates,
        confidence,
        vec![
            number("nearest teammate (units)", nearest),
            number("limit (units)", FAR),
            text("my place", ctx.m.place(ctx.me)),
            text("teammate's place", their_place),
            number("teammates alive", teammates.len() as u32),
        ],
        "Consider staying within about 450 units of a teammate when you expect a fight. In my \
         data 39% of deaths at that distance were traded (62 of 157), and 6% (10 of 157) beyond \
         1000 units.",
    )
}

/// The player was still blind and had moved towards the killer since the flash.
fn peeked_while_flashed(ctx: &DeathContext) -> Option<Flag> {
    let (_, killer) = ctx.killer?;
    if ctx.me.blind_left < FLASHED_SECONDS {
        return None;
    }
    let blind =
        ctx.m.blinds.iter().rev().find(|b| {
            b.victim == ctx.player && b.tick < ctx.kill.tick && b.round == ctx.kill.round
        })?;
    let start = ctx.m.at(ctx.player, blind.tick)?;
    let towards = distance(start.pos, killer.pos) - distance(ctx.me.pos, killer.pos);
    if towards < PEEK_UNITS || distance(start.pos, ctx.me.pos) < PEEK_UNITS {
        return None;
    }
    flag(
        ctx,
        Rule::PeekedWhileFlashed,
        Confidence::Medium,
        vec![
            number("blind time left (s)", ctx.me.blind_left),
            number("flash duration (s)", blind.seconds),
            number("moved towards killer (units)", towards),
            number("speed (units/s)", ctx.me.speed()),
            text("flash from", if blind.friendly { "own team" } else { "enemy" }),
        ],
        "Consider backing into cover until the flash has worn off, or turning away before it \
         goes off.",
    )
}

/// At least half of the shots in the last duel were inaccurate because of
/// movement.
fn shot_while_moving(ctx: &DeathContext) -> Option<Flag> {
    let (_, killer) = ctx.killer?;
    let range = distance(killer.pos, ctx.me.pos);
    if range < CLOSE_RANGE {
        return None;
    }
    let from = ctx.kill.tick - ctx.m.ticks_in(DUEL_SECONDS);
    // SMGs and shotguns are made for moving, so they are left out.
    let shots: Vec<&Shot> = ctx
        .m
        .shots
        .iter()
        .filter(|s| s.player == ctx.player && s.tick >= from && s.tick <= ctx.kill.tick)
        .filter(|s| matches!(s.weapon.kind(), Kind::Rifle | Kind::Sniper | Kind::Pistol))
        .collect();
    let moving: Vec<&&Shot> =
        shots.iter().filter(|s| s.inaccuracy_move >= s.inaccuracy * MOVING_SHARE).collect();
    let worst = moving.iter().max_by(|a, b| a.inaccuracy.total_cmp(&b.inaccuracy))?;
    if worst.inaccuracy <= 0.0 || moving.len() * 2 < shots.len() {
        return None;
    }
    let speed = ctx.m.at(ctx.player, worst.tick).map_or(0.0, PlayerTick::speed);
    let confidence = match worst.weapon.kind() {
        Kind::Pistol => Confidence::Medium,
        _ => Confidence::High,
    };
    flag(
        ctx,
        Rule::ShotWhileMoving,
        confidence,
        vec![
            text("weapon", worst.weapon.name()),
            number("shots in the last 3 s", shots.len() as u32),
            number("of them moving", moving.len() as u32),
            number("speed at the worst shot (units/s)", speed),
            number("part of inaccuracy from moving", worst.inaccuracy_move / worst.inaccuracy),
            // The angle times the distance is the radius of the spread there. A
            // head is about 5 units in radius.
            number("spread at killer's distance (units)", worst.inaccuracy * range),
            number("distance to killer (units)", range),
        ],
        "Consider pressing the opposite key to stop before the first bullet. Practice it as one \
         motion: strafe, stop, shoot.",
    )
}

/// Died with `MANY_GRENADES` or more, not counting decoys, later than
/// `EARLY_SECONDS` into the round.
fn unused_utility(ctx: &DeathContext) -> Option<Flag> {
    let carried: Vec<(Grenade, u8)> =
        ctx.me.grenades().filter(|(g, _)| *g != Grenade::Decoy).collect();
    let count: u32 = carried.iter().map(|(_, n)| u32::from(*n)).sum();
    if count < MANY_GRENADES || ctx.time() < EARLY_SECONDS {
        return None;
    }
    let value: i32 = carried.iter().map(|&(g, n)| g.price(ctx.side) * i32::from(n)).sum();
    let names: Vec<String> = carried
        .iter()
        .map(|(g, n)| if *n > 1 { format!("{n} {}", g.name()) } else { g.name().to_string() })
        .collect();
    let has = |g| carried.iter().any(|(c, _)| *c == g);
    let suggestion = if has(Grenade::Flash) {
        "Consider flashing for yourself or a teammate before taking the fight. A flash in the \
         inventory is worth nothing after you die."
    } else {
        "Consider using this earlier to take space or to slow the enemy down, before you are in \
         a gunfight with it."
    };
    flag(
        ctx,
        Rule::UnusedUtility,
        Confidence::Medium,
        vec![
            text("carried", names.join(", ")),
            number("grenades", count),
            number("value ($)", value),
            number("seconds into the round", ctx.time()),
        ],
        suggestion,
    )
}

/// The player had contact with the killer, went out of sight, came back to the
/// same spot looking the same way, and died.
fn repeeked(ctx: &DeathContext) -> Option<Flag> {
    let (killer, killer_state) = ctx.killer?;
    let m = ctx.m;
    let from = (ctx.kill.tick - m.ticks_in(REPEEK_SECONDS)).max(ctx.round.freeze_end_tick);
    let rows = m.span(ctx.player, from, ctx.kill.tick);

    // Every tick with contact: seen by the killer, damage between us, or a shot
    // that was aimed at them.
    let mut contact: Vec<i32> = rows
        .iter()
        .filter(|t| killer < 16 && t.spotted_by >> killer & 1 == 1)
        .map(|t| t.tick)
        .collect();
    let pair = [Some(ctx.player), Some(killer)];
    contact.extend(
        m.damage
            .iter()
            .filter(|d| d.tick >= from && d.tick <= ctx.kill.tick)
            .filter(|d| pair.contains(&d.attacker) && pair.contains(&Some(d.victim)))
            .map(|d| d.tick),
    );
    contact.extend(m.shots.iter().filter_map(|s| {
        if s.player != ctx.player || s.tick < from || s.tick > ctx.kill.tick {
            return None;
        }
        let (me, them) = (m.before(ctx.player, s.tick + 1)?, m.before(killer, s.tick + 1)?);
        (angle_between(s.angles[1], yaw_to(me.pos, them.pos)) < 5.0).then_some(s.tick)
    }));
    contact.push(ctx.kill.tick);
    contact.sort_unstable();

    // The last break in contact splits "before" from "again".
    let limit = m.ticks_in(BREAK_SECONDS);
    let at = contact.windows(2).rposition(|w| w[1] - w[0] >= limit)?;
    let (left, back) = (contact[at], contact[at + 1]);

    let first = m.before(ctx.player, left + 1)?;
    let moved = distance(first.pos, ctx.me.pos);
    let away = m
        .span(ctx.player, left, back)
        .iter()
        .map(|t| distance(t.pos, first.pos))
        .fold(0.0, f32::max);
    let turned =
        angle_between(yaw_to(first.pos, killer_state.pos), yaw_to(ctx.me.pos, killer_state.pos))
            .max(angle_between(first.yaw, ctx.me.yaw));
    if moved > SAME_SPOT || away < LEFT_SPOT || turned > SAME_ANGLE {
        return None;
    }
    flag(
        ctx,
        Rule::RepeekedSameAngle,
        Confidence::Medium,
        vec![
            number("first contact ended (s before death)", m.seconds(ctx.kill.tick - left)),
            number("out of contact (s)", m.seconds(back - left)),
            number("moved away (units)", away),
            number("distance between the two spots (units)", moved),
            number("view angle difference (degrees)", turned),
        ],
        "The enemy knew where you would be. Consider peeking from a different spot, waiting for \
         them to move, or using a flash first.",
    )
}

/// Compass direction from one point to another, in degrees.
pub fn yaw_to(from: Vec3, to: Vec3) -> f32 {
    crate::math::atan2_degrees(to[1] - from[1], to[0] - from[0])
}

/// Difference between two directions, 0 to 180.
pub fn angle_between(a: f32, b: f32) -> f32 {
    let d = (a - b).rem_euclid(360.0);
    d.min(360.0 - d)
}

/// Checks the buy of one round. The first of these that fits is reported:
///
/// 1. a full buy while the rest of the team saves
/// 2. saving with enough money while the rest of the team has a full buy
/// 3. a rifle or sniper without armor although there was money for it
/// 4. at most one grenade although the next full buy was already paid for
pub fn poor_buy(m: &Match, round: usize, player: PlayerId) -> Option<Flag> {
    let r = m.rounds.get(round)?;
    let me = r.players.get(player)?.as_ref()?;
    let team: Vec<&RoundPlayer> = r
        .team(me.side)
        .filter(|&p| p != player && crate::stats::played(m, round, p))
        .filter_map(|p| r.players[p].as_ref())
        .collect();
    let state = m.at(player, r.freeze_end_tick)?;
    if team.is_empty()
        || me.start_money.max(team.iter().map(|p| p.start_money).max()?) <= PISTOL_ROUND_MONEY
    {
        return None;
    }
    let team_average = team.iter().map(|p| p.equipment_value).sum::<i32>() / team.len() as i32;
    let grenades: u32 = state.utility.iter().map(|&n| u32::from(n)).sum();
    let big_gun = matches!(me.weapon.kind(), Kind::Rifle | Kind::Sniper);

    let (confidence, suggestion) = if me.equipment_value >= FULL_BUY
        && me.spent >= LOW_BUY
        && team_average < LOW_BUY
    {
        (
            Confidence::Medium,
            "You bought while the team saved. Consider saving with them, so that everyone can \
             buy in the same round.",
        )
    } else if me.equipment_value < LOW_BUY
        && me.start_money >= RIFLE_MONEY
        && team_average >= FULL_BUY
    {
        (
            Confidence::Medium,
            "The team had a full buy and you had the money for one. Consider buying with them, \
             or asking for a drop.",
        )
    } else if big_gun && !me.armor && me.money_left >= KEVLAR {
        (
            Confidence::High,
            "You had a rifle or sniper and money left, but no armor. Consider buying armor first: without \
             it you flinch and die to fewer bullets.",
        )
    } else if me.equipment_value >= FULL_BUY && grenades <= 1 && me.money_left >= RIFLE_MONEY {
        (
            Confidence::Medium,
            "You had enough money left for another full buy but took almost no grenades. \
             Consider buying the full set in a round like this.",
        )
    } else {
        return None;
    };
    Some(Flag {
        rule: Rule::PoorBuy,
        round: r.number,
        tick: r.freeze_end_tick,
        confidence,
        evidence: vec![
            number("start money ($)", me.start_money),
            number("spent ($)", me.spent),
            number("money left ($)", me.money_left),
            number("my equipment ($)", me.equipment_value),
            number("teammates' average equipment ($)", team_average),
            text("weapon", me.weapon.name()),
            text("armor", if me.armor { "yes" } else { "no" }),
            number("grenades", grenades),
        ],
        command: goto(m, r.freeze_end_tick),
        suggestion: suggestion.to_string(),
    })
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::panic)]
mod tests {
    use super::*;
    use crate::testing::Builder;
    use crate::weapon::Weapon;
    use Side::{Ct, T};

    /// Player 0 (T) is killed by player 2 (CT) 30 seconds into the round. The
    /// killer is 800 units away on the x axis. The teammate is `mate` units away.
    fn duel(mate: f32) -> (Builder, impl Fn(PlayerId, &mut PlayerTick)) {
        let mut b = Builder::new(&[T, T, Ct, Ct]);
        b.round(Ct);
        b.kill(30.0, 2, 0);
        let place = move |p: PlayerId, t: &mut PlayerTick| match p {
            1 => t.pos = [0.0, mate, 0.0],
            2 | 3 => t.pos = [800.0, 0.0, 0.0],
            _ => {}
        };
        (b, place)
    }

    fn rules_of(m: &Match) -> Vec<Rule> {
        let r = review(m, 0);
        r.deaths.iter().flat_map(|d| &d.flags).chain(&r.other_flags).map(|f| f.rule).collect()
    }

    fn find(m: &Match, rule: Rule) -> Option<Flag> {
        review(m, 0).deaths.into_iter().flat_map(|d| d.flags).find(|f| f.rule == rule)
    }

    fn value(flag: &Flag, name: &str) -> f32 {
        match flag.evidence.iter().find(|e| e.name.starts_with(name)).unwrap().value {
            Value::Number(n) => n,
            Value::Text(_) => panic!("{name} is a text"),
        }
    }

    #[test]
    fn untraded_and_far() {
        let (b, place) = duel(1500.0);
        let m = b.build_with(place);
        assert_eq!(rules_of(&m), [Rule::UntradedDeath, Rule::FarFromTeammates]);
        let f = find(&m, Rule::FarFromTeammates).unwrap();
        assert_eq!(value(&f, "nearest teammate"), 1500.0);
        assert_eq!(f.confidence, Confidence::Medium);
        // 30 s is tick 1920, and the command starts 6 s earlier.
        assert_eq!((f.tick, f.command.as_str()), (1920, "demo_gototick 1536"));
    }

    #[test]
    fn near_teammate_is_not_far() {
        let (b, place) = duel(1000.0);
        assert_eq!(rules_of(&b.build_with(place)), [Rule::UntradedDeath]);
    }

    #[test]
    fn traded_death_has_no_flag() {
        let (mut b, place) = duel(300.0);
        b.kill(33.0, 1, 2);
        let m = b.build_with(place);
        assert!(rules_of(&m).is_empty());
        assert!(review(&m, 0).deaths[0].traded);
    }

    #[test]
    fn last_one_alive_can_not_be_traded() {
        let mut b = Builder::new(&[T, T, Ct, Ct]);
        b.round(Ct);
        b.kill(10.0, 2, 1).kill(30.0, 2, 0);
        assert!(rules_of(&b.build()).is_empty());
    }

    /// Disconnecting before the round starts is a death for the game.
    #[test]
    fn deaths_in_the_freeze_time_are_ignored() {
        let mut b = Builder::new(&[T, T, Ct, Ct]);
        b.round(Ct).kill(30.0, 2, 0);
        let tick = b.m.rounds[0].freeze_end_tick - 100;
        b.m.kills[0].tick = tick;
        let mut m = b.build();
        // The builder has no records of the freeze time.
        m.ticks[0].insert(0, PlayerTick { tick: tick - 1, health: 100, ..Default::default() });
        let r = review(&m, 0);
        assert_eq!((r.deaths.len(), r.judged()), (1, 0));
        assert_eq!(r.deaths[0].cost, 0.0);
    }

    #[test]
    fn deaths_after_the_round_are_ignored() {
        let (mut b, place) = duel(1500.0);
        b.end_at(20.0);
        let r = review(&b.build_with(place), 0);
        assert!(!r.deaths[0].in_play && r.deaths[0].flags.is_empty());
        assert_eq!(r.deaths[0].cost, 0.0);
    }

    fn blind(b: &mut Builder, seconds: f32) {
        b.m.blinds.push(Blind {
            tick: b.tick(29.0),
            round: 0,
            attacker: Some(2),
            victim: 0,
            seconds,
            friendly: false,
        });
    }

    /// Walks towards the killer in the last second, blind for a while.
    fn blind_walk(speed: f32, blind_ticks: i32) -> impl Fn(PlayerId, &mut PlayerTick) {
        move |p, t| match p {
            0 if t.tick >= 29 * 64 => {
                t.pos = [(t.tick - 29 * 64) as f32 / 64.0 * speed, 0.0, 0.0];
                t.blind_left = ((29 * 64 + blind_ticks - t.tick) as f32 / 64.0).max(0.0);
            }
            2 | 3 => t.pos = [800.0, 0.0, 0.0],
            _ => {}
        }
    }

    #[test]
    fn peeking_while_flashed() {
        let (mut b, _) = duel(0.0);
        blind(&mut b, 2.0);
        let f = find(&b.build_with(blind_walk(100.0, 128)), Rule::PeekedWhileFlashed).unwrap();
        assert!((value(&f, "blind time left") - 1.0).abs() < 0.05);
        assert!((value(&f, "moved towards") - 98.4).abs() < 0.5);
        // Standing still, backing away, or a flash that has worn off.
        for (speed, ticks) in [(0.0, 128), (-100.0, 128), (100.0, 70)] {
            assert_eq!(
                find(&b.build_with(blind_walk(speed, ticks)), Rule::PeekedWhileFlashed),
                None
            );
        }
    }

    fn shots(b: &mut Builder, weapon: u16, moving: &[f32]) {
        for (i, share) in moving.iter().enumerate() {
            b.m.shots.push(Shot {
                tick: b.tick(29.0) + i as i32 * 6,
                round: 0,
                player: 0,
                weapon: Weapon(weapon),
                angles: [0.0, 0.0],
                inaccuracy: 0.05,
                inaccuracy_move: 0.05 * share,
                inaccuracy_air: 0.0,
                recoil_index: i as f32,
            });
        }
    }

    #[test]
    fn shooting_while_moving() {
        const AK: u16 = 7;
        const MAC10: u16 = 17;
        let flagged = |weapon, moving: &[f32]| {
            let (mut b, place) = duel(0.0);
            shots(&mut b, weapon, moving);
            find(&b.build_with(place), Rule::ShotWhileMoving)
        };
        let f = flagged(AK, &[0.9, 0.0]).unwrap();
        assert_eq!((value(&f, "of them moving"), f.confidence), (1.0, Confidence::High));
        // 0.05 radians over 800 units.
        assert_eq!(value(&f, "spread at killer"), 40.0);
        assert_eq!(flagged(AK, &[0.9, 0.0, 0.0]), None);
        assert_eq!(flagged(AK, &[0.4, 0.4]), None);
        assert_eq!(flagged(MAC10, &[0.9, 0.9]), None);
        assert_eq!(flagged(AK, &[]), None);
    }

    #[test]
    fn unused_utility() {
        let flagged = |utility: Utility, seconds: f32| {
            let mut b = Builder::new(&[T, T, Ct, Ct]);
            b.round(Ct);
            b.kill(seconds, 2, 0);
            find(&b.build_with(move |_, t| t.utility = utility), Rule::UnusedUtility)
        };
        let f = flagged([2, 1, 0, 1, 0], 30.0).unwrap();
        // Two flashes, a smoke and a molotov.
        assert_eq!((value(&f, "grenades"), value(&f, "value")), (4.0, 1100.0));
        assert_eq!(flagged([1, 0, 0, 0, 1], 30.0), None);
        assert_eq!(flagged([2, 1, 0, 1, 0], 10.0), None);
    }

    /// Seen by the killer from 24 to 25 s and again from 29.5 s on. In between
    /// the player walks `away` units and ends up `offset` units from the start.
    fn repeek(away: f32, offset: f32) -> Option<Flag> {
        let (b, _) = duel(0.0);
        let m = b.build_with(move |p, t| {
            let s = t.tick as f32 / 64.0;
            match p {
                0 => {
                    t.pos[1] = if s < 25.0 {
                        0.0
                    } else if s < 29.0 {
                        away
                    } else {
                        offset
                    };
                    if (24.0..25.0).contains(&s) || s >= 29.5 {
                        t.spotted_by = 1 << 2;
                    }
                }
                2 | 3 => t.pos = [800.0, 0.0, 0.0],
                _ => {}
            }
        });
        find(&m, Rule::RepeekedSameAngle)
    }

    #[test]
    fn repeeking() {
        let f = repeek(80.0, 10.0).unwrap();
        assert!((value(&f, "out of contact") - 4.5).abs() < 0.05);
        assert_eq!(value(&f, "moved away"), 80.0);
        // Never left the spot: the enemy peeked, not the player.
        assert_eq!(repeek(20.0, 10.0), None);
        // Came back somewhere else.
        assert_eq!(repeek(300.0, 250.0), None);
    }

    /// Edits the buy of player 0 and gives everyone else `team` in equipment.
    fn buy(team: i32, grenades: u8, change: impl Fn(&mut RoundPlayer)) -> Option<Flag> {
        let mut b = Builder::new(&[T, T, Ct, Ct]);
        b.round(Ct);
        for p in b.m.rounds[0].players.iter_mut().flatten() {
            p.equipment_value = team;
        }
        change(b.m.rounds[0].players[0].as_mut().unwrap());
        poor_buy(&b.build_with(move |_, t| t.utility = [grenades, 0, 0, 0, 0]), 0, 0)
    }

    #[test]
    fn buys() {
        let reason = |f: Option<Flag>| f.unwrap().suggestion;
        assert!(buy(4500, 2, |p| p.equipment_value = 4500).is_none());
        assert!(reason(buy(1000, 2, |p| p.equipment_value = 4500)).contains("team saved"));
        assert!(reason(buy(4500, 2, |p| {
            p.equipment_value = 700;
            p.weapon = Weapon(4);
        }))
        .contains("full buy and you had the money"));
        assert!(reason(buy(4500, 2, |p| {
            p.equipment_value = 3000;
            p.armor = false;
        }))
        .contains("no armor"));
        assert!(reason(buy(4500, 1, |p| {
            p.equipment_value = 4500;
            p.money_left = 5000;
        }))
        .contains("almost no grenades"));
    }

    /// The buy belongs to the round, also if the player dies when it is over.
    #[test]
    fn a_death_after_the_round_keeps_the_buy_flag() {
        let mut b = Builder::new(&[T, T, Ct, Ct]);
        b.round(Ct).kill(30.0, 2, 0);
        b.end_at(20.0);
        for (p, state) in b.m.rounds[0].players.iter_mut().enumerate() {
            let state = state.as_mut().unwrap();
            state.start_money = 4500;
            (state.equipment_value, state.spent) = if p == 0 { (4500, 4000) } else { (500, 0) };
        }
        let r = review(&b.build(), 0);
        assert!(!r.deaths[0].in_play && r.deaths[0].flags.is_empty());
        assert_eq!(r.other_flags.iter().map(|f| f.rule).collect::<Vec<_>>(), [Rule::PoorBuy]);
    }

    #[test]
    fn pistol_rounds_have_no_buy_flags() {
        let mut b = Builder::new(&[T, T]);
        b.round(T);
        for p in b.m.rounds[0].players.iter_mut().flatten() {
            p.start_money = 800;
            p.equipment_value = 200;
        }
        assert_eq!(poor_buy(&b.build(), 0, 0), None);
    }

    #[test]
    fn angles() {
        assert_eq!(angle_between(170.0, -170.0), 20.0);
        assert_eq!(angle_between(-90.0, 270.0), 0.0);
        assert_eq!(yaw_to([0.0; 3], [0.0, 5.0, 0.0]), 90.0);
    }
}
