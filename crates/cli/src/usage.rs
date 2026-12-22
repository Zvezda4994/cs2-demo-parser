//! The `usage` and `heatmap` commands.

use crate::files::for_each_match;
use crate::AnyResult;
use demo_analysis::heatmap::{Heatmap, What};
use demo_analysis::model::Side;
use demo_analysis::usage::{self, Usage};
use serde_json::json;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

pub fn run(demos: &[PathBuf], who: &str, side: Option<Side>, as_json: bool) -> AnyResult {
    let all = for_each_match(demos, Some(who), |_, m, me| {
        let one = |p| usage::compute(m, p, |_, s| side.is_none_or(|wanted| wanted == s));
        let mut others = Usage::default();
        for p in (0..m.players.len()).filter(|&p| Some(p) != me) {
            others.add(&one(p));
        }
        (me.map(one).unwrap_or_default(), others)
    })?;
    let (mut mine, mut others) = (Usage::default(), Usage::default());
    for (a, b) in &all {
        mine.add(a);
        others.add(b);
    }
    if as_json {
        println!("{}", serde_json::to_string_pretty(&json!({ "mine": mine, "others": others }))?);
    } else {
        print(&mine, &others);
    }
    Ok(())
}

fn print(mine: &Usage, others: &Usage) {
    println!("{} matches, {} rounds. Others: everyone else in them.\n", mine.matches, mine.rounds);
    println!("me:     {}", mine.basis());
    println!("others: {}\n", others.basis());
    println!("{:<48} {:>8} {:>8}", "", "me", "others");
    for line in usage::TABLE {
        let (a, b, digits) = ((line.value)(mine), (line.value)(others), line.digits);
        println!("{:<48} {a:>8.digits$} {b:>8.digits$}", line.name);
    }
    println!("\nKills and deaths in play:");
    println!("{:<24} {:>8} {:>6} {:>6}", "place", "time", "kills", "deaths");
    for (name, p) in mine.busiest_places().into_iter().take(12) {
        let name = if name.is_empty() { "(no name)" } else { name };
        println!("{name:<24} {:>6.0} s {:>6} {:>6}", p.seconds, p.kills, p.deaths);
    }
}

/// Writes one picture (or JSON file) per map into a folder.
pub fn heatmaps(
    demos: &[PathBuf],
    who: &str,
    what: What,
    side: Option<Side>,
    folder: &Path,
    as_json: bool,
) -> AnyResult {
    let all = for_each_match(demos, Some(who), |_, m, me| {
        let mut map = Heatmap::default();
        if let Some(me) = me {
            map.add(m, me, what, side);
        }
        (m.map.clone(), map)
    })?;
    let mut maps: BTreeMap<String, (usize, Heatmap)> = BTreeMap::new();
    for (name, map) in all {
        let (matches, sum) = maps.entry(name).or_default();
        *matches += 1;
        sum.merge(map);
    }
    std::fs::create_dir_all(folder)
        .map_err(|e| format!("can't create the folder {}: {e}", folder.display()))?;
    let what_name = format!("{what:?}").to_lowercase();
    for (name, (matches, map)) in maps {
        // The map name comes from the demo, so it must not choose a path.
        let safe: String =
            name.chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '_' }).collect();
        let side_name = side.map_or(String::new(), |s| format!(" {}", s.name()));
        let extension = if as_json { "json" } else { "svg" };
        let file = format!("{safe}_{what_name}{}.{extension}", side_name.replace(' ', "_"));
        let path = folder.join(file);
        let content = if as_json {
            serde_json::to_string(&json!({
                "map": name, "matches": matches, "what": what, "total": map.total(), "cell_size": demo_analysis::heatmap::CELL,
                "cells": map.cells.iter().map(|(c, v)| json!([c.0, c.1, v])).collect::<Vec<_>>(),
            }))?
        } else {
            let total = match what {
                What::Time => format!("{:.0} seconds alive", map.total()),
                What::Kills => format!("{:.0} kills in play", map.total()),
                What::Deaths => format!("{:.0} deaths in play", map.total()),
                What::Utility => format!("{:.0} grenades", map.total()),
            };
            map.svg(&format!("{who}{side_name}: {total}, {name}, {matches} matches"))
        };
        std::fs::write(&path, content)
            .map_err(|e| format!("can't write {}: {e}", path.display()))?;
        println!("{}", path.display());
    }
    Ok(())
}
