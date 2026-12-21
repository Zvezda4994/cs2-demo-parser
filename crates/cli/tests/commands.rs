//! Runs the program on a made-up demo.
#![allow(clippy::unwrap_used)]

use serde_json::Value as Json;
use std::path::PathBuf;
use std::process::{Command, Output};

/// Every test writes its own file, because tests run at the same time.
fn demo(test: &str) -> PathBuf {
    let path = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("{test}.dem"));
    std::fs::write(&path, test_demo::match_file()).unwrap();
    path
}

fn run(test: &str, command: &str, options: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_cs2demo"))
        .arg(command)
        .arg(demo(test))
        .args(options)
        .output()
        .unwrap()
}

fn text(out: &Output) -> String {
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    String::from_utf8(out.stdout.clone()).unwrap()
}

fn json(out: &Output) -> Json {
    serde_json::from_str(&text(out)).unwrap()
}

#[test]
fn info() {
    let out = text(&run("info", "info", &[]));
    assert!(out.contains("de_test") && out.contains("Charlie"), "{out}");
}

#[test]
fn match_json_with_player_filter() {
    let all = json(&run("match", "match", &[]));
    assert_eq!(all["kills"].as_array().unwrap().len(), 5);
    let one = json(&run("match_one", "match", &["--player", "cHARLIE"]));
    // One kill and one death.
    assert_eq!(one["kills"].as_array().unwrap().len(), 2);
}

#[test]
fn ticks_csv() {
    let out = text(&run("ticks", "ticks", &["--player", "alpha", "--every", "64"]));
    let mut lines = out.lines();
    assert!(lines.next().unwrap().starts_with("tick,steam_id,x,y,z,vel_x"));
    assert!(lines.all(|l| l.contains(",1001,")));
}

#[test]
fn stats_json() {
    let out = json(&run("stats", "stats", &["--json", "--player", "delta"]));
    let players = out[0]["players"].as_array().unwrap();
    assert_eq!((players.len(), players[0]["kills"].as_i64()), (1, Some(2)));
}

#[test]
fn review_text_and_json() {
    let out = text(&run("review", "review", &["--player", "bravo"]));
    // 2164 is the death, minus 6 seconds.
    assert!(out.contains("demo_gototick 1780"), "{out}");
    assert!(out.contains("Died with unused utility"), "{out}");
    let out = json(&run("review_json", "review", &["--player", "bravo", "--json"]));
    assert_eq!(out["ranking"][0]["rule"], "untraded_death");
}

#[test]
fn unknown_player_is_an_error() {
    let out = run("unknown", "review", &["--player", "nobody"]);
    assert_eq!(out.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&out.stderr).contains("nobody"));
}

#[test]
fn not_a_demo() {
    let out =
        Command::new(env!("CARGO_BIN_EXE_cs2demo")).arg("info").arg("Cargo.toml").output().unwrap();
    assert_eq!(out.status.code(), Some(1));
    assert!(!String::from_utf8_lossy(&out.stderr).contains("panicked"));
}
