//! The `review` command.

use crate::files::{file_name, for_each_match};
use crate::AnyResult;
use demo_analysis::review::{rank, review, Death, Mistake, Review};
use serde_json::json;
use std::path::PathBuf;

/// The reviews of one demo.
struct Reviewed {
    file: String,
    /// Player names, for JSON, where players are numbers.
    players: Vec<String>,
    mine: Review,
    others: Vec<Review>,
}

pub fn run(demos: &[PathBuf], who: &str, json: bool, all_deaths: bool) -> AnyResult {
    let reviewed = for_each_match(demos, Some(who), |path, m, me| {
        let me = me.unwrap_or(0);
        Reviewed {
            file: file_name(path),
            players: m.players.iter().map(|p| p.name.clone()).collect(),
            mine: review(m, me),
            others: (0..m.players.len()).filter(|&p| p != me).map(|p| review(m, p)).collect(),
        }
    })?;
    let mut files = Vec::new();
    let (mut players, mut mine, mut others) = (Vec::new(), Vec::new(), Vec::new());
    for r in reviewed {
        files.push(r.file);
        players.push(r.players);
        mine.push(r.mine);
        others.extend(r.others);
    }
    let ranking = rank(&mine, &others);
    if json {
        let out =
            json!({ "ranking": ranking, "files": files, "matches": mine, "players": players });
        println!("{}", serde_json::to_string_pretty(&out)?);
        return Ok(());
    }
    for (i, r) in mine.iter().enumerate() {
        print_match(i, &files, r, all_deaths);
    }
    print_ranking(&ranking, &mine);
    Ok(())
}

pub fn run_everyone(demos: &[PathBuf]) -> AnyResult {
    let reviews: Vec<Review> = for_each_match(demos, None, |_, m, _| {
        (0..m.players.len()).map(|p| review(m, p)).collect::<Vec<_>>()
    })?
    .into_iter()
    .flatten()
    .collect();
    println!("{}", serde_json::to_string_pretty(&reviews)?);
    Ok(())
}

fn print_match(index: usize, files: &[String], r: &Review, all_deaths: bool) {
    println!(
        "==== Match {} of {}: {}, {} rounds, {} deaths\n     {}\n",
        index + 1,
        files.len(),
        r.map,
        r.rounds,
        r.deaths.len(),
        files[index]
    );
    for d in &r.deaths {
        if all_deaths || !d.flags.is_empty() {
            print_death(d);
        }
    }
    for f in &r.other_flags {
        println!("Round {} (survived)", f.round);
        print_flag(f);
    }
}

fn print_death(d: &Death) {
    let result = if d.round_won { "won" } else { "lost" };
    let bomb = if d.bomb_planted { ", bomb planted" } else { "" };
    println!(
        "Round {} ({}, {result}): died at {:.0} s in {}, {}v{}{bomb}",
        d.round,
        d.side.name(),
        d.time,
        if d.place.is_empty() { "an unnamed area" } else { &d.place },
        d.team_alive,
        d.enemies_alive,
    );
    if d.after_round {
        println!("  The round was already decided.\n");
        return;
    }
    println!("  estimated cost: {:.0}% chance to win the round", d.cost * 100.0);
    println!("  {}", d.command);
    for moment in &d.timeline {
        println!("  {:>5.1} s  {}", -moment.before, moment.text);
    }
    for f in &d.flags {
        print_flag(f);
    }
    println!();
}

fn print_flag(f: &demo_analysis::review::Flag) {
    println!("  [{}] confidence {}, tick {}", f.rule.title(), f.confidence.name(), f.tick);
    let evidence: Vec<String> =
        f.evidence.iter().map(|e| format!("{}: {}", e.name, e.value)).collect();
    println!("      {}", evidence.join("; "));
    println!("      {}", f.suggestion);
}

fn print_ranking(ranking: &[Mistake], mine: &[Review]) {
    let deaths: usize = mine.iter().map(|r| r.deaths.len()).sum();
    let rounds: usize = mine.iter().map(|r| r.rounds).sum();
    println!(
        "==== Most costly recurring mistakes over {} matches, {rounds} rounds, {deaths} deaths\n",
        mine.len()
    );
    println!(
        "Sorted by estimated cost, weighted by confidence. The cost is the win chance lost in"
    );
    println!("the deaths that have the flag, in rounds. One death can have several flags, so the");
    println!("costs can't be added up, and they don't prove that the mistake lost the round.\n");
    for (i, x) in ranking.iter().enumerate() {
        let habit = if x.recurring { "" } else { " (too few to call it a habit)" };
        println!("{}. {}{habit}", i + 1, x.title);
        println!(
            "   {} times in {} of {} matches, cost {:.1} rounds (weighted {:.1})",
            x.count,
            x.matches,
            mine.len(),
            x.cost,
            x.score
        );
        println!("   my rate {:.0}%, everyone else {:.0}%", x.rate * 100.0, x.others_rate * 100.0);
        for e in &x.examples {
            println!(
                "   match {} round {}: {} (cost {:.0}%)",
                e.demo + 1,
                e.round,
                e.command,
                e.cost * 100.0
            );
        }
        println!("   Limits: {}\n", x.limits);
    }
}
