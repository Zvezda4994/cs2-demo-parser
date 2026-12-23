//! The round timeline: a strip for each round and the list of what happened in it.

use crate::report::goto_button;
use demo_analysis::heatmap::escape;
use demo_analysis::model::*;
use demo_analysis::review::Review;
use demo_analysis::Match;

/// The rows of a strip.
#[derive(Clone, Copy, PartialEq)]
enum Lane {
    MyKills,
    TheirKills,
    Utility,
    Bomb,
}

const LANES: [(Lane, &str); 4] = [
    (Lane::MyKills, "my team's kills"),
    (Lane::TheirKills, "enemy kills"),
    (Lane::Utility, "my grenades"),
    (Lane::Bomb, "bomb"),
];

struct Event {
    tick: i32,
    /// None for things that are only in the list.
    lane: Option<Lane>,
    /// I did it or it happened to me.
    me: bool,
    text: String,
}

pub fn rounds(m: &Match, me: PlayerId, mine: &Review) -> String {
    let mut h = String::from(
        "<h2 id=\"rounds\">Round timeline</h2>\n<p class=\"muted small\">One strip per round, from the \
         end of the freeze time until the round was decided. All strips have the same scale. The \
         filled marks are mine: my kills, my deaths, my grenades. Open a round for the list, with \
         seconds since the end of the freeze time.</p>\n",
    );
    let length = |r: &Round| m.seconds(r.end_tick - r.freeze_end_tick).max(0.0);
    let longest = m.rounds.iter().map(length).fold(1.0, f32::max);
    for (i, r) in m.rounds.iter().enumerate() {
        if let Some(player) = r.players.get(me).and_then(Option::as_ref) {
            h += &round(m, me, mine, i, r, player, length(r) / longest);
        }
    }
    h
}

fn round(
    m: &Match,
    me: PlayerId,
    mine: &Review,
    index: usize,
    r: &Round,
    player: &RoundPlayer,
    share: f32,
) -> String {
    let side = player.side;
    let events = events(m, me, index, r, side);
    let result = match r.winner {
        Some(winner) if winner == side => "won",
        Some(_) => "lost",
        None => "not decided",
    };
    let kills = m
        .kills
        .iter()
        .filter(|k| k.round == index && k.attacker == Some(me) && !k.friendly)
        .count();
    let died = mine.deaths.iter().any(|d| d.round == r.number);
    let mut h = format!(
        "<details class=\"card round\" id=\"timeline{n}\">\n<summary><span class=\"head\">Round {n}, {}, \
         {result}</span> <span class=\"muted\">{}, {kills} K{}, ${} of equipment, {}</span>\n",
        side.name(),
        reason(r.reason),
        if died { ", died" } else { "" },
        player.equipment_value,
        escape(player.weapon.name()),
        n = r.number,
    );
    h += &format!("<div class=\"lanes\" style=\"--share:{:.1}%\">\n", share * 100.0);
    let ticks = (r.end_tick - r.freeze_end_tick).max(1) as f32;
    for (lane, name) in LANES {
        h += &format!("<span>{name}</span><div class=\"lane\"><div>");
        for e in events.iter().filter(|e| e.lane == Some(lane) && r.in_play(e.tick)) {
            let at = (e.tick - r.freeze_end_tick) as f32 / ticks * 100.0;
            let class = if e.me { " class=\"me\"" } else { "" };
            let seconds = seconds(m, r, e.tick);
            h += &format!("<i{class} style=\"left:{at:.1}%\" title=\"{seconds}: {}\"></i>", e.text);
        }
        h += "</div></div>\n";
    }
    h += "</div></summary>\n<div class=\"inside one\"><div class=\"time\">\n";
    for e in &events {
        let class = if e.me { " class=\"mine\"" } else { "" };
        h += &format!("<span>{}</span><span{class}>{}</span>\n", seconds(m, r, e.tick), e.text);
    }
    h += "</div>\n<p>";
    h += &goto_button(&format!("demo_gototick {}", r.freeze_end_tick.max(0)));
    if died {
        h += &format!(" <a href=\"#round{}\">review of my death</a>", r.number);
    }
    h + "</p></div>\n</details>\n"
}

fn seconds(m: &Match, r: &Round, tick: i32) -> String {
    format!("{:.0} s", m.seconds(tick - r.freeze_end_tick))
}

fn reason(reason: EndReason) -> &'static str {
    match reason {
        EndReason::BombExploded => "bomb exploded",
        EndReason::BombDefused => "bomb defused",
        EndReason::Elimination => "one team eliminated",
        EndReason::TimeRanOut => "time ran out",
        EndReason::Surrender => "surrender",
        EndReason::Other => "other end",
    }
}

/// Everything in a round, in order. The texts are ready for HTML.
fn events(m: &Match, me: PlayerId, index: usize, r: &Round, side: Side) -> Vec<Event> {
    let name = |p: PlayerId| m.players.get(p).map_or(String::new(), |p| escape(&p.name));
    let mut out = Vec::new();
    for k in m.kills.iter().filter(|k| k.round == index) {
        let weapon = escape(&k.weapon);
        let text = match k.attacker {
            Some(a) if a != k.victim => format!("{} killed {} ({weapon}", name(a), name(k.victim)),
            _ => format!("{} died ({weapon}", name(k.victim)),
        };
        let headshot = if k.headshot { ", headshot" } else { "" };
        let team = if k.friendly && k.attacker != Some(k.victim) { ", own team" } else { "" };
        // A death without a killer goes to the side that gains from it.
        let mine = r.side(k.victim) != Some(side);
        out.push(Event {
            tick: k.tick,
            lane: Some(if mine { Lane::MyKills } else { Lane::TheirKills }),
            me: k.attacker == Some(me) || k.victim == me,
            text: format!("{text}{headshot}{team})"),
        });
    }
    for g in m.grenades.iter().filter(|g| g.round == index && g.player == me) {
        let blinded = m.blinds.iter().filter(|b| {
            b.attacker == Some(me)
                && !b.friendly
                && Some(b.tick) == g.effect_tick
                && b.round == index
        });
        let text = match (g.kind, blinded.count()) {
            (demo_analysis::weapon::Grenade::Flash, 0) => ", blinded no enemy".to_string(),
            (demo_analysis::weapon::Grenade::Flash, 1) => ", blinded 1 enemy".to_string(),
            (demo_analysis::weapon::Grenade::Flash, n) => format!(", blinded {n} enemies"),
            _ => String::new(),
        };
        out.push(Event {
            tick: g.throw_tick,
            lane: Some(Lane::Utility),
            me: true,
            text: format!("I threw a {}{text}", g.kind.name()),
        });
    }
    if let Some(plant) = r.plant {
        let who = plant
            .player
            .map_or("the bomb was planted".into(), |p| format!("{} planted the bomb", name(p)));
        let me = plant.player == Some(me);
        out.push(Event { tick: plant.tick, lane: Some(Lane::Bomb), me, text: who });
    }
    let end = match r.winner {
        Some(winner) => format!("{} won: {}", winner.name(), reason(r.reason)),
        None => "the recording ends".into(),
    };
    out.push(Event { tick: r.end_tick, lane: None, me: false, text: end });
    // Stable, so the end comes after a kill in the same tick.
    out.sort_by_key(|e| e.tick);
    out
}
