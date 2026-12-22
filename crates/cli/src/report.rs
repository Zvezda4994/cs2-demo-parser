//! The `report` command: one match as a single HTML file.
//!
//! The page loads nothing from outside and works without a server. The only script
//! copies a console command when its button is clicked.

use crate::files::for_each_match;
use crate::AnyResult;
use demo_analysis::heatmap::{escape, Heatmap, What};
use demo_analysis::model::*;
use demo_analysis::review::{rank, review, Death, Flag, Mistake, Review};
use demo_analysis::stats::{self, Stats};
use demo_analysis::usage::{self, Usage};
use demo_analysis::Match;
use std::path::{Path, PathBuf};

const STYLE: &str = include_str!("report.css");
const SCRIPT: &str = "
for (const b of document.querySelectorAll('button.goto')) {
  b.addEventListener('click', async () => {
    const command = b.dataset.command;
    try { await navigator.clipboard.writeText(command); b.textContent = 'copied'; }
    catch { b.textContent = 'could not copy'; }
    setTimeout(() => { b.textContent = command; }, 1200);
  });
}
function openTarget() {
  const target = location.hash && document.getElementById(location.hash.slice(1));
  if (target && target.tagName === 'DETAILS') target.open = true;
}
addEventListener('hashchange', openTarget);
openTarget();
";

pub fn run(demo: &Path, who: &str, out: Option<PathBuf>) -> AnyResult {
    let pages = for_each_match(&[demo.to_path_buf()], Some(who), |path, m, me| {
        let stem = path.file_stem().unwrap_or_default().to_string_lossy().into_owned();
        (stem, page(m, me.unwrap_or(0)))
    })?;
    if pages.len() > 1 && out.is_some() {
        return Err("--out only works with a single demo".into());
    }
    for (stem, html) in pages {
        let path = out.clone().unwrap_or_else(|| Path::new("out").join(stem + ".html"));
        if let Some(folder) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
            std::fs::create_dir_all(folder)
                .map_err(|e| format!("can't create the folder {}: {e}", folder.display()))?;
        }
        std::fs::write(&path, html).map_err(|e| format!("can't write {}: {e}", path.display()))?;
        println!("{}", path.display());
    }
    Ok(())
}

fn page(m: &Match, me: PlayerId) -> String {
    let all = stats::compute(m, |_, _| true);
    let mine = review(m, me);
    let others: Vec<Review> =
        (0..m.players.len()).filter(|&p| p != me).map(|p| review(m, p)).collect();
    let ranking = rank(std::slice::from_ref(&mine), &others);
    let name = escape(&m.players[me].name);
    let (map, s) = (escape(&m.map), &all[me]);
    let lost = s.rounds.saturating_sub(s.rounds_won);

    let mut h = format!(
        "<!DOCTYPE html>\n<html lang=\"en\">\n<head>\n<meta charset=\"utf-8\">\n\
         <meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\n\
         <title>{name} on {map}</title>\n<style>\n{STYLE}</style>\n</head>\n<body>\n<main>\n\
         <h1>{name} on {map}</h1>\n\
         <p class=\"muted\">{} rounds won, {lost} lost</p>\n",
        s.rounds_won
    );
    h += &tiles(s);
    h += "<h2>Rounds</h2>\n<p class=\"muted small\">Side, won or lost, my kills. A round where I \
          died links to that death.</p>\n";
    h += &rounds(m, me, &mine);
    h +=
        "<h2>What cost the most</h2>\n<p class=\"muted small\">Sorted by estimated cost, weighted \
          by confidence. The cost is the chance to win the round that was lost in the deaths with \
          this flag, in rounds. A death can have several flags, so the costs can't be added \
          up, and they don't prove that the mistake lost the round. Under each rule it says \
          what the rates are a share of.</p>\n";
    h += &mistakes(&ranking);
    h += "<h2>Deaths</h2>\n<p class=\"muted small\">The flags come from simple rules. They mean \
          \"look at this again\", not \"this was wrong\". Click a command to copy it, then paste it \
          into the game's console while the demo is playing.</p>\n";
    h += &format!(
        "<p class=\"muted small\">{} deaths, {} of them in play, which is after the freeze time and before the \
         round was decided. The rules judge only those.</p>\n",
        mine.deaths.len(),
        mine.judged()
    );
    for d in &mine.deaths {
        h += &death(m, d);
    }
    for f in &mine.other_flags {
        h += &format!(
            "<div class=\"card inside\"><div><b>Round {}</b>, alive when it was decided</div>{}</div>\n",
            f.round,
            flag(f)
        );
    }
    h += &utility_and_positions(m, me);
    h += &heatmaps(m, me);
    h += &scoreboard(m, me, &all);
    h + "</main>\n<script>" + SCRIPT + "</script>\n</body>\n</html>\n"
}

fn tiles(s: &Stats) -> String {
    let tiles = [
        ("kills / deaths / assists", format!("{}/{}/{}", s.kills, s.deaths, s.assists)),
        ("damage per round played", format!("{:.1}", s.adr())),
        ("KAST rounds", format!("{} of {}", s.kast_rounds, s.rounds)),
        ("kills with a headshot", format!("{} of {}", s.headshots, s.kills)),
        (
            "opening duels won",
            format!("{} of {}", s.opening_kills, s.opening_kills + s.opening_deaths),
        ),
        ("clutches won", format!("{} of {}", s.clutches_won, s.clutches_won + s.clutches_lost)),
    ];
    let tiles: String = tiles
        .iter()
        .map(|(label, value)| {
            format!("<div class=\"card\"><b>{value}</b><span class=\"muted small\">{label}</span></div>\n")
        })
        .collect();
    format!("<div class=\"tiles\">\n{tiles}</div>\n")
}

fn rounds(m: &Match, me: PlayerId, mine: &Review) -> String {
    let mut h = String::from("<div class=\"rounds\">\n");
    for (i, r) in m.rounds.iter().enumerate() {
        let Some(side) = r.side(me) else { continue };
        let kills =
            m.kills.iter().filter(|k| k.round == i && k.attacker == Some(me) && !k.friendly);
        let won = r.winner == Some(side);
        let class = if won { " class=\"won\"" } else { "" };
        let died = mine.deaths.iter().any(|d| d.round == r.number);
        let text = format!(
            "<b>{}</b> {}<br>{}<br>{} K{}",
            r.number,
            side.name(),
            if won { "won" } else { "lost" },
            kills.count(),
            if died { ", died" } else { "" }
        );
        h += &if died {
            format!("<a href=\"#round{}\"{class}>{text}</a>\n", r.number)
        } else {
            format!("<div{class}>{text}</div>\n")
        };
    }
    h + "</div>\n"
}

fn mistakes(ranking: &[Mistake]) -> String {
    if ranking.is_empty() {
        return "<p>No rule fired in this match.</p>\n".into();
    }
    let rows: String = ranking
        .iter()
        .map(|x| {
            let few = if x.recurring { "" } else { " (too few to call it a habit)" };
            format!(
                "<tr><td class=\"wrap\">{}{few}<br><span class=\"small muted\">Out of: {}.<br>{}</span></td>\
                 <td>{}</td><td>{:.1}</td><td>{:.1}</td><td>{}</td><td>{}</td></tr>\n",
                x.title,
                x.out_of,
                escape(x.limits),
                x.count,
                x.cost,
                x.score,
                x.mine,
                x.others
            )
        })
        .collect();
    format!(
        "<div class=\"card scroll\"><table>\n<tr><th>rule</th><th>times</th><th>cost</th>\
         <th>weighted</th><th>my rate</th><th>others</th></tr>\n{rows}</table></div>\n"
    )
}

fn goto_button(command: &str) -> String {
    let command = escape(command);
    format!("<button class=\"goto\" data-command=\"{command}\">{command}</button>")
}

fn death(m: &Match, d: &Death) -> String {
    let killer = d.killer.map_or("nobody".into(), |k| escape(&m.players[k].name));
    let place = if d.place.is_empty() { "an unnamed area" } else { &d.place };
    let mut h = format!(
        "<details class=\"card\" id=\"round{}\">\n<summary><span class=\"head\">Round {}, {}, {}</span> \
         <span class=\"muted\">{} at {:.0} s, {}v{}{}, by {killer} ({})</span><br>",
        d.round,
        d.round,
        d.side.name(),
        if d.round_won { "won" } else { "lost" },
        escape(place),
        d.time,
        d.team_alive,
        d.enemies_alive,
        if d.bomb_planted { " with the bomb planted" } else { "" },
        escape(&d.killer_weapon),
    );
    if !d.in_play {
        return h + "<span class=\"chip\">not in play, not judged</span></summary></details>\n";
    }
    h += &format!("<span class=\"chip\">cost about {:.0}%</span>", d.cost * 100.0);
    for f in &d.flags {
        h += &format!("<span class=\"chip\">{}</span>", f.rule.title());
    }
    h += "</summary>\n<div class=\"inside\">\n<div><h3>The seconds before</h3><div class=\"time\">\n";
    for moment in &d.timeline {
        h += &format!(
            "<span>{:.1} s</span><span>{}</span>\n",
            // Adding 0 turns -0 into 0.
            (-moment.before * 10.0).round() / 10.0 + 0.0,
            escape(&moment.text)
        );
    }
    h += &format!("</div><p>{}</p></div>\n<div>", goto_button(&d.command));
    if d.flags.is_empty() {
        h += "<p class=\"muted\">No rule fired.</p>";
    }
    h += &d.flags.iter().map(flag).collect::<String>();
    h + "</div>\n</div>\n</details>\n"
}

fn flag(f: &Flag) -> String {
    let evidence: String = f
        .evidence
        .iter()
        .map(|e| format!("<dt>{}</dt><dd>{}</dd>", escape(e.name), escape(&e.value.to_string())))
        .collect();
    format!(
        "<div class=\"flag\"><h3>{} <span class=\"muted small\">{} confidence, tick {}</span></h3>\
         <dl>{evidence}</dl><p>{}</p></div>\n",
        f.rule.title(),
        f.confidence.name(),
        f.tick,
        escape(&f.suggestion)
    )
}

fn utility_and_positions(m: &Match, me: PlayerId) -> String {
    let mine = usage::compute(m, me, |_, _| true);
    let mut others = Usage::default();
    for p in (0..m.players.len()).filter(|&p| p != me) {
        others.add(&usage::compute(m, p, |_, _| true));
    }
    let rows: String = usage::TABLE
        .iter()
        .map(|line| {
            format!(
                "<tr><td>{}</td><td>{:.*}</td><td>{:.*}</td></tr>\n",
                escape(line.name),
                line.digits,
                (line.value)(&mine),
                line.digits,
                (line.value)(&others)
            )
        })
        .collect();
    let places: String = mine
        .busiest_places()
        .iter()
        .take(12)
        .map(|(name, p)| {
            let name = if name.is_empty() { "(no name)" } else { name };
            format!(
                "<tr><td>{}</td><td>{:.0} s</td><td>{}</td><td>{}</td></tr>\n",
                escape(name),
                p.seconds,
                p.kills,
                p.deaths
            )
        })
        .collect();
    format!(
        "<h2>Utility and positions</h2>\n<p class=\"muted small\">Me: {}.<br>Others together: \
         {}.<br>Kills and deaths by place are those in play.</p>\n<div class=\"two\">\n<div class=\"card scroll\"><table>\n\
         <tr><th></th><th>me</th><th>others</th></tr>\n{rows}</table></div>\n\
         <div class=\"card scroll\"><table>\n<tr><th>place</th><th>time</th><th>kills</th>\
         <th>deaths</th></tr>\n{places}</table></div>\n</div>\n",
        mine.basis(),
        others.basis()
    )
}

fn heatmaps(m: &Match, me: PlayerId) -> String {
    let mut h = String::from(
        "<h2>Where it happened</h2>\n<p class=\"muted small\">Squares of 64 units, north at the top. \
         Grey is everywhere that anyone walked in this match. Point at a square for its number.</p>\n\
         <div class=\"maps\">\n",
    );
    for (title, what) in [
        ("deaths in play", What::Deaths),
        ("kills in play, where I stood", What::Kills),
        ("seconds alive", What::Time),
        ("grenades, where they went off", What::Utility),
    ] {
        let mut map = Heatmap::default();
        map.add(m, me, what, None);
        let (total, picture) = (map.total(), map.svg(""));
        h += &format!("<figure class=\"card\"><h3>{total:.0} {title}</h3>\n{picture}</figure>\n");
    }
    h + "</div>\n"
}

fn scoreboard(m: &Match, me: PlayerId, all: &[Stats]) -> String {
    // My team first, then by damage. The teams are those of the first round.
    let team = |p: PlayerId| m.rounds.iter().find_map(|r| Some((r.side(p)?, r.side(me)?)));
    let is_mine = |p: PlayerId| team(p).is_some_and(|(a, b)| a == b);
    let mut order: Vec<PlayerId> = (0..all.len()).filter(|&p| all[p].rounds > 0).collect();
    order.sort_by(|&a, &b| is_mine(b).cmp(&is_mine(a)).then(all[b].adr().total_cmp(&all[a].adr())));
    let rows: String = order
        .iter()
        .map(|&p| {
            let s = &all[p];
            format!(
                "<tr{}><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{:.1}</td>\
                 <td>{:.0}%</td><td>{}-{}</td><td>{}</td><td>{}</td><td>{}</td></tr>\n",
                if p == me { " class=\"me\"" } else { "" },
                escape(&m.players[p].name),
                if is_mine(p) { "mine" } else { "enemy" },
                s.rounds,
                s.kills,
                s.deaths,
                s.assists,
                s.adr(),
                s.kast() * 100.0,
                s.opening_kills,
                s.opening_deaths,
                s.trade_kills,
                format_args!("{} of {}", s.clutches_won, s.clutches_won + s.clutches_lost),
                s.utility_damage
            )
        })
        .collect();
    format!(
        "<h2>Everyone</h2>\n<p class=\"muted small\">ADR and KAST are per round played. D has \
         every death, as on the scoreboard, also those out of play.</p>\n<div class=\"card scroll\"><table>\n<tr><th>player</th><th>team</th>\
         <th>rounds</th><th>K</th><th>D</th><th>A</th><th>ADR</th><th>KAST</th><th>opening duels</th><th>trades</th>\
         <th>clutches</th><th>utility damage</th></tr>\n{rows}</table></div>\n"
    )
}
