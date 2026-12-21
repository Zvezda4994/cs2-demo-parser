//! The `stats` command.

use crate::matches::{find_player, load};
use crate::AnyResult;
use demo_analysis::model::Side;
use demo_analysis::stats::{self, Stats};
use demo_analysis::Match;
use serde::Serialize;
use std::path::PathBuf;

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

pub fn run(demos: &[PathBuf], player: Option<&str>, side: Option<Side>, json: bool) -> AnyResult {
    let mut output = Vec::new();
    for demo in demos {
        let m = load(demo)?;
        let only = player.map(|who| find_player(&m, who)).transpose()?;
        let all = stats::compute(&m, |_, s| side.is_none_or(|wanted| wanted == s));
        let mut order: Vec<usize> =
            (0..all.len()).filter(|&p| only.map_or(all[p].rounds > 0, |o| o == p)).collect();
        order.sort_by(|&a, &b| all[b].adr().total_cmp(&all[a].adr()));
        if json {
            let rows: Vec<Row> = order.iter().map(|&p| row(&m, p, &all[p])).collect();
            output.push(
                serde_json::json!({ "map": m.map, "rounds": m.rounds.len(), "players": rows }),
            );
        } else {
            print_table(&m, &order, &all);
        }
    }
    if json {
        println!("{}", serde_json::to_string_pretty(&output)?);
    }
    Ok(())
}

fn row<'a>(m: &'a Match, player: usize, stats: &'a Stats) -> Row<'a> {
    Row {
        steam_id: m.players[player].steam_id.to_string(),
        name: &m.players[player].name,
        adr: stats.adr(),
        kast: stats.kast(),
        headshot_rate: stats.headshot_rate(),
        stats,
    }
}

fn print_table(m: &Match, order: &[usize], all: &[Stats]) {
    let won = |side| m.rounds.iter().filter(|r| r.winner == Some(side)).count();
    println!(
        "{}  {} rounds ({} won by T, {} by CT)",
        m.map,
        m.rounds.len(),
        won(Side::T),
        won(Side::Ct)
    );
    println!(
        "{:<20} {:>3} {:>3} {:>3} {:>6} {:>5} {:>4} {:>9} {:>6} {:>6} {:>8} {:>5}",
        "player",
        "K",
        "D",
        "A",
        "ADR",
        "KAST",
        "HS%",
        "open K/D",
        "trade",
        "traded",
        "clutches",
        "util"
    );
    for &p in order {
        let s = &all[p];
        println!(
            "{:<20} {:>3} {:>3} {:>3} {:>6.1} {:>4.0}% {:>3.0}% {:>9} {:>6} {:>6} {:>8} {:>5}",
            m.players[p].name.chars().take(20).collect::<String>(),
            s.kills,
            s.deaths,
            s.assists,
            s.adr(),
            s.kast() * 100.0,
            s.headshot_rate() * 100.0,
            format!("{}/{}", s.opening_kills, s.opening_deaths),
            s.trade_kills,
            s.traded_deaths,
            format!("{}/{}", s.clutches_won, s.clutches_won + s.clutches_lost),
            s.utility_damage,
        );
    }
}
