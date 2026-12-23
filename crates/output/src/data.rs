//! The JSON and CSV outputs.

use demo_analysis::heatmap::{Heatmap, What, CELL};
use demo_analysis::model::{Flags, PlayerId, Side};
use demo_analysis::review::{rank, review, Mistake, Review};
use demo_analysis::stats::{self, Stats};
use demo_analysis::usage::{self, Usage};
use demo_analysis::Match;
use serde::Serialize;
use serde_json::{json, Value as Json};
use std::io::{self, Write};

#[derive(Serialize)]
struct Row<'a> {
    steam_id: String,
    name: &'a str,
    adr: f32,
    kast: f32,
    headshot_rate: f32,
    #[serde(flatten)]
    stats: &'a Stats,
}

/// Players who were in a round, best ADR first. With `only` just that one.
pub fn by_adr(all: &[Stats], only: Option<PlayerId>) -> Vec<PlayerId> {
    let mut order: Vec<PlayerId> =
        (0..all.len()).filter(|&p| only.map_or(all[p].rounds > 0, |o| o == p)).collect();
    order.sort_by(|&a, &b| all[b].adr().total_cmp(&all[a].adr()));
    order
}

/// The stats of the players in `order`.
pub fn stats(m: &Match, all: &[Stats], order: &[PlayerId]) -> Json {
    let rows: Vec<Row> = order
        .iter()
        .map(|&p| Row {
            steam_id: m.players[p].steam_id.to_string(),
            name: &m.players[p].name,
            adr: all[p].adr(),
            kast: all[p].kast(),
            headshot_rate: all[p].headshot_rate(),
            stats: &all[p],
        })
        .collect();
    json!({ "map": m.map, "rounds": m.rounds.len(), "players": rows })
}

/// A review with the player's ranking in that match alone.
#[derive(Serialize)]
pub struct Ranked {
    #[serde(flatten)]
    review: Review,
    ranking: Vec<Mistake>,
}

/// The review of every player.
pub fn reviews(m: &Match) -> Vec<Ranked> {
    let all: Vec<Review> = (0..m.players.len()).map(|p| review(m, p)).collect();
    all.iter()
        .map(|mine| {
            let others: Vec<Review> =
                all.iter().filter(|r| r.player != mine.player).cloned().collect();
            let ranking = rank(std::slice::from_ref(mine), &others);
            Ranked { review: mine.clone(), ranking }
        })
        .collect()
}

/// How a player uses utility, and the same for everyone else together.
pub fn usage(m: &Match, player: PlayerId, side: Option<Side>) -> (Usage, Usage) {
    let one = |p| usage::compute(m, p, |_, s| side.is_none_or(|wanted| wanted == s));
    let mut others = Usage::default();
    for p in (0..m.players.len()).filter(|&p| p != player) {
        others.add(&one(p));
    }
    (one(player), others)
}

/// The numbers of a heatmap as `[column, row, amount]`.
pub fn heatmap(map: &Heatmap, name: &str, matches: usize, what: What) -> Json {
    json!({
        "map": name, "matches": matches, "what": what, "total": map.total(), "cell_size": CELL,
        "cells": map.cells.iter().map(|(c, v)| json!([c.0, c.1, v])).collect::<Vec<_>>(),
    })
}

/// What the web page needs to let someone pick a player.
pub fn summary(m: &Match, warning: Option<String>) -> Json {
    let all = stats::compute(m, |_, _| true);
    let players: Vec<_> = by_adr(&all, None)
        .into_iter()
        .map(|p| {
            let s = &all[p];
            let side = m.rounds.iter().find_map(|r| r.side(p));
            json!({
                "id": p, "name": m.players[p].name, "first_side": side,
                "rounds": s.rounds, "kills": s.kills, "deaths": s.deaths, "adr": s.adr(),
            })
        })
        .collect();
    json!({
        "map": m.map, "rounds": m.rounds.len(), "warning": warning, "players": players,
        "tick_records": m.ticks.iter().map(Vec::len).sum::<usize>(),
    })
}

/// Takes out what says who played: names, Steam IDs and the version of the game.
/// `me` becomes player 1, then come my teammates and then the others.
pub fn anonymize(m: &mut Match, me: PlayerId) {
    let first = |p: PlayerId| {
        m.rounds.iter().find_map(|r| Some((r.side(p)?, r.side(me)?))).is_some_and(|(a, b)| a == b)
    };
    let mut order: Vec<PlayerId> = (0..m.players.len()).collect();
    order.sort_by_key(|&p| (p != me, !first(p)));
    for (i, p) in order.into_iter().enumerate() {
        m.players[p].name = format!("Player {}", i + 1);
        m.players[p].steam_id = 0;
    }
    m.build = 0;
}

/// The record of every `every`th tick as CSV.
pub fn ticks(
    m: &Match,
    only: Option<PlayerId>,
    every: i32,
    out: &mut impl Write,
) -> io::Result<()> {
    let every = every.max(1);
    writeln!(
        out,
        "tick,steam_id,x,y,z,vel_x,vel_y,vel_z,pitch,yaw,health,armor,helmet,defuser,weapon,weapon_id,ammo,\
         flash,smoke,he,fire,decoy,money,equipment_value,blind_left,scoped,walking,ducking,\
         on_ground,has_bomb,spotted_by,place"
    )?;
    for (id, rows) in m.ticks.iter().enumerate() {
        if only.is_some_and(|o| o != id) {
            continue;
        }
        let steam_id = m.players[id].steam_id;
        for t in rows.iter().filter(|t| t.tick % every == 0) {
            let [x, y, z] = t.pos;
            let [vx, vy, vz] = t.vel;
            let f = |bit| u8::from(t.flags.has(bit));
            let [flash, smoke, he, fire, decoy] = t.utility;
            writeln!(
                out,
                "{},{steam_id},{x:.3},{y:.3},{z:.3},{vx:.2},{vy:.2},{vz:.2},{:.3},{:.3},{},{},{},{},\
                 {},{},{},{flash},{smoke},{he},{fire},{decoy},{},{},{:.2},{},{},{},{},{},{},{}",
                t.tick,
                t.pitch,
                t.yaw,
                t.health,
                t.armor,
                f(Flags::HELMET),
                f(Flags::DEFUSER),
                t.weapon.name(),
                t.weapon.0,
                t.ammo,
                t.money,
                t.equipment_value,
                t.blind_left,
                f(Flags::SCOPED),
                f(Flags::WALKING),
                f(Flags::DUCKING),
                f(Flags::ON_GROUND),
                f(Flags::HAS_BOMB),
                t.spotted_by,
                m.place(t),
            )?;
        }
    }
    Ok(())
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn nobody_is_left_in_an_anonymous_match() {
        let (mut m, _) = demo_analysis::load(&test_demo::match_file()).unwrap();
        let before = m.players.clone();
        anonymize(&mut m, 2);
        assert_eq!(m.players[2].name, "Player 1");
        // Charlie and Delta are in one team.
        assert_eq!(m.players[3].name, "Player 2");
        let mut text = summary(&m, None).to_string() + &serde_json::to_string(&m).unwrap();
        for p in 0..m.players.len() {
            text += &crate::report::page(&m, p);
        }
        for p in before {
            assert!(!text.contains(&p.name) && !text.contains(&p.steam_id.to_string()));
        }
    }
}
