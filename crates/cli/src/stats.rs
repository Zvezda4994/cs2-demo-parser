//! The `stats` command.

use crate::files::{file_name, for_each_match};
use crate::AnyResult;
use demo_analysis::model::Side;
use demo_analysis::stats::{self, Stats};
use demo_analysis::Match;
use serde::Serialize;
use serde_json::{json, Value as Json};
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
    let computed = for_each_match(demos, player, |path, m, only| {
        let all = stats::compute(m, |_, s| side.is_none_or(|wanted| wanted == s));
        let mut order: Vec<usize> =
            (0..all.len()).filter(|&p| only.map_or(all[p].rounds > 0, |o| o == p)).collect();
        order.sort_by(|&a, &b| all[b].adr().total_cmp(&all[a].adr()));
        if json {
            let rows: Vec<Row> = order.iter().map(|&p| row(m, p, &all[p])).collect();
            let rounds = m.rounds.len();
            let file = file_name(path);
            let out = json!({ "file": file, "map": m.map, "rounds": rounds, "players": rows });
            (out, String::new())
        } else {
            (Json::Null, table(m, &order, &all))
        }
    })?;
    if json {
        let all: Vec<Json> = computed.into_iter().map(|(json, _)| json).collect();
        println!("{}", serde_json::to_string_pretty(&all)?);
    } else {
        for (_, table) in computed {
            println!("{table}");
        }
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

fn table(m: &Match, order: &[usize], all: &[Stats]) -> String {
    let mut out = String::new();
    let won = |side| m.rounds.iter().filter(|r| r.winner == Some(side)).count();
    out += &format!(
        "{}  {} rounds ({} won by T, {} by CT)\n",
        m.map,
        m.rounds.len(),
        won(Side::T),
        won(Side::Ct)
    );
    out += &format!(
        "{:<20} {:>3} {:>3} {:>3} {:>3} {:>6} {:>5} {:>4} {:>9} {:>6} {:>6} {:>8} {:>5}\n",
        "player",
        "rds",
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
        out += &format!(
            "{:<20} {:>3} {:>3} {:>3} {:>3} {:>6.1} {:>4.0}% {:>3.0}% {:>9} {:>6} {:>6} {:>8} {:>5}\n",
            m.players[p].name.chars().take(20).collect::<String>(),
            s.rounds,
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
    out +=
        "ADR and KAST are per round played (rds), HS% is out of K. D has every death, as on the\n\
            scoreboard, also those out of play.\n";
    out
}
