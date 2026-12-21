//! What happened in the seconds before a death.

use super::rules::{angle_between, yaw_to};
use super::DeathContext;
use crate::model::*;
use serde::Serialize;

const SECONDS: f32 = 8.0;

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Moment {
    pub tick: i32,
    /// Seconds before the death.
    pub before: f32,
    pub text: String,
}

pub fn before_death(ctx: &DeathContext) -> Vec<Moment> {
    let m = ctx.m;
    let end = ctx.kill.tick;
    let from = (end - m.ticks_in(SECONDS)).max(ctx.round.freeze_end_tick);
    let me = Some(ctx.player);
    let name = |p: Option<PlayerId>| p.map_or("the world", |p| m.players[p].name.as_str());
    let in_window = |tick: i32| tick >= from && tick <= end;
    let mut out: Vec<(i32, String)> = Vec::new();

    // Where I was, every two seconds.
    let step = m.ticks_in(2.0);
    for t in m.span(ctx.player, from, end) {
        if (end - 1 - t.tick) % step == 0 {
            out.push((t.tick, state(m, t)));
        }
    }
    for k in m.kills.iter().filter(|k| k.round == ctx.kill.round && in_window(k.tick)) {
        if k.victim != ctx.player {
            let who = if ctx.round.side(k.victim) == Some(ctx.side) { "teammate" } else { "enemy" };
            let by = if k.attacker == me { "I" } else { name(k.attacker) };
            out.push((
                k.tick,
                format!("{by} killed {who} {} ({})", name(Some(k.victim)), k.weapon),
            ));
        }
    }
    for d in m.damage.iter().filter(|d| in_window(d.tick)) {
        if d.victim == ctx.player {
            let text = format!("lost {} health to {} ({})", d.health, name(d.attacker), d.weapon);
            out.push((d.tick, text));
        } else if d.attacker == me {
            let text = format!("hit {} for {} ({})", name(Some(d.victim)), d.health, d.weapon);
            out.push((d.tick, text));
        }
    }
    for b in m.blinds.iter().filter(|b| in_window(b.tick) && b.victim == ctx.player) {
        let from = if b.friendly { "teammate " } else { "" };
        out.push((b.tick, format!("flashed for {:.1} s by {from}{}", b.seconds, name(b.attacker))));
    }
    for g in m.grenades.iter().filter(|g| in_window(g.throw_tick) && g.player == ctx.player) {
        out.push((g.throw_tick, format!("threw a {}", g.kind.name())));
    }
    out.extend(bursts(ctx, from));
    out.extend(first_seen(ctx, from));
    out.push((end, death(ctx)));

    // Stable, so things in the same tick keep the order from above.
    out.sort_by_key(|(tick, _)| *tick);
    out.into_iter()
        .map(|(tick, text)| Moment { tick, before: m.seconds(end - tick), text })
        .collect()
}

fn state(m: &Match, t: &PlayerTick) -> String {
    let place = if m.place(t).is_empty() { "unnamed area" } else { m.place(t) };
    let motion = match t.speed() {
        s if s < 5.0 => "standing".to_string(),
        s => format!("moving at {s:.0}"),
    };
    let duck = if t.flags.has(Flags::DUCKING) { ", crouched" } else { "" };
    format!("{place}, {motion}{duck}, {} health, holding {}", t.health, t.weapon.name())
}

/// Groups shots that follow each other within half a second.
fn bursts(ctx: &DeathContext, from: i32) -> Vec<(i32, String)> {
    let m = ctx.m;
    let shots: Vec<&Shot> = m
        .shots
        .iter()
        .filter(|s| s.player == ctx.player && s.tick >= from && s.tick <= ctx.kill.tick)
        .collect();
    shots
        .chunk_by(|a, b| b.tick - a.tick <= m.ticks_in(0.5) && a.weapon == b.weapon)
        .map(|burst| {
            let moving = burst.iter().filter(|s| s.inaccuracy_move * 2.0 >= s.inaccuracy).count();
            let plural = if burst.len() == 1 { "shot" } else { "shots" };
            let extra = if moving > 0 { format!(", {moving} while moving") } else { String::new() };
            let text =
                format!("fired {} {plural} ({}){extra}", burst.len(), burst[0].weapon.name());
            (burst[0].tick, text)
        })
        .collect()
}

/// When the killer first saw me in the last sighting before the death, and how
/// far my crosshair was from them.
fn first_seen(ctx: &DeathContext, from: i32) -> Option<(i32, String)> {
    let (killer, _) = ctx.killer?;
    let rows = ctx.m.span(ctx.player, from, ctx.kill.tick);
    let seen = |t: &&PlayerTick| killer < 16 && t.spotted_by >> killer & 1 == 1;
    let start = rows.iter().rev().skip_while(|t| !seen(t)).take_while(seen).last()?;
    let them = ctx.m.at(killer, start.tick)?;
    let off = angle_between(start.yaw, yaw_to(start.pos, them.pos));
    Some((start.tick, format!("spotted by the killer, my crosshair was {off:.0} degrees off them")))
}

fn death(ctx: &DeathContext) -> String {
    let k = ctx.kill;
    let mut text = match (ctx.killer, k.attacker) {
        (Some((killer, state)), _) => format!(
            "killed by {} ({}) from {:.0} units",
            ctx.m.players[killer].name,
            k.weapon,
            distance(state.pos, ctx.me.pos)
        ),
        (None, Some(a)) if a != ctx.player => {
            format!("killed by {} ({})", ctx.m.players[a].name, k.weapon)
        }
        _ => format!("died ({})", k.weapon),
    };
    for (yes, what) in [
        (k.headshot, "headshot"),
        (k.wallbang, "through a wall"),
        (k.through_smoke, "through smoke"),
        (k.friendly, "own team"),
    ] {
        if yes {
            text.push_str(", ");
            text.push_str(what);
        }
    }
    text
}
