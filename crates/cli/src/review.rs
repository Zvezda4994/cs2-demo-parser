//! The `review` command.

use crate::matches::{find_player, load};
use crate::AnyResult;
use demo_analysis::review::{rank, review, Death, Mistake, Review};
use demo_analysis::Match;
use serde_json::json;
use std::path::PathBuf;

pub fn run(demos: &[PathBuf], who: &str, json: bool, all_deaths: bool) -> AnyResult {
    let mut mine: Vec<Review> = Vec::new();
    let mut others: Vec<Review> = Vec::new();
    let mut matches: Vec<Match> = Vec::new();
    for demo in demos {
        let mut m = load(demo)?;
        let me = find_player(&m, who)?;
        mine.push(review(&m, me));
        others.extend((0..m.players.len()).filter(|&p| p != me).map(|p| review(&m, p)));
        // The tick records are large and not needed for printing.
        m.ticks.clear();
        matches.push(m);
    }
    let ranking = rank(&mine, &others);
    if json {
        let names: Vec<Vec<&str>> =
            matches.iter().map(|m| m.players.iter().map(|p| p.name.as_str()).collect()).collect();
        let out = json!({ "ranking": ranking, "matches": mine, "players": names });
        println!("{}", serde_json::to_string_pretty(&out)?);
        return Ok(());
    }
    for (i, r) in mine.iter().enumerate() {
        print_match(i, demos.len(), r, all_deaths);
    }
    print_ranking(&ranking, &mine);
    Ok(())
}

pub fn run_everyone(demos: &[PathBuf]) -> AnyResult {
    let mut reviews: Vec<Review> = Vec::new();
    for demo in demos {
        let m = load(demo)?;
        reviews.extend((0..m.players.len()).map(|p| review(&m, p)));
    }
    println!("{}", serde_json::to_string_pretty(&reviews)?);
    Ok(())
}

fn print_match(index: usize, count: usize, r: &Review, all_deaths: bool) {
    println!(
        "==== Match {} of {count}: {}, {} rounds, {} deaths\n",
        index + 1,
        r.map,
        r.rounds,
        r.deaths.len()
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
