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
    let first = &out["ranking"][0];
    assert_eq!(first["rule"], "untraded_death");
    assert_eq!(first["mine"], serde_json::json!({ "count": 1, "out_of": 1, "rate": 1.0 }));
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

#[test]
fn folders_and_patterns() {
    let folder = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("folder");
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join("a.dem"), test_demo::match_file()).unwrap();
    std::fs::write(folder.join("b.dem"), test_demo::match_file()).unwrap();
    std::fs::write(folder.join("broken.dem"), b"not a demo").unwrap();
    let review = |path: PathBuf| {
        let mut command = Command::new(env!("CARGO_BIN_EXE_cs2demo"));
        command.arg("review").arg(path).args(["--player", "bravo", "--json"]).output().unwrap()
    };
    let out = review(folder.clone());
    // The broken one is skipped, but not silently.
    assert!(String::from_utf8_lossy(&out.stderr).contains("skipped broken.dem"));
    assert_eq!(json(&out)["files"], serde_json::json!(["a.dem", "b.dem"]));
    let out = review(folder.join("a*.dem"));
    assert_eq!(json(&out)["files"], serde_json::json!(["a.dem"]));
}

#[test]
fn usage_table_and_json() {
    let out = text(&run("usage", "usage", &["--player", "alpha"]));
    assert!(out.contains("1 matches, 2 rounds") && out.contains("Spawn"), "{out}");
    let out = json(&run("usage_json", "usage", &["--player", "alpha", "--json"]));
    // One flash in the match, and it blinded one enemy for 2 seconds.
    assert_eq!(out["mine"]["thrown"], serde_json::json!([1, 0, 0, 0, 0]));
    assert_eq!(out["mine"]["enemy_blind_seconds"], 2.0);
    let ct = json(&run("usage_ct", "usage", &["--player", "alpha", "--json", "--side", "ct"]));
    assert_eq!(ct["mine"]["rounds"], 0);
}

fn folder(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(name)
}

#[test]
fn heatmap_files() {
    let out = folder("heatmaps");
    let options = ["--player", "alpha", "--out", out.to_str().unwrap()];
    text(&run("heatmap", "heatmap", &options));
    assert!(std::fs::read_to_string(out.join("de_test_deaths.svg")).unwrap().starts_with("<svg"));
    text(&run("heatmap_json", "heatmap", &[&options[..], &["--json", "--side", "t"]].concat()));
    let file = std::fs::read_to_string(out.join("de_test_deaths_T.json")).unwrap();
    let map: Json = serde_json::from_str(&file).unwrap();
    // Alpha died at x = 384 in the first round and at 0 in the second one.
    assert_eq!(map["cells"], serde_json::json!([[0, 0, 1.0], [6, 0, 1.0]]));
}

#[test]
fn web_report() {
    let path = folder("report").join("page.html");
    text(&run("report", "report", &["--player", "bravo", "--out", path.to_str().unwrap()]));
    let page = std::fs::read_to_string(path).unwrap();
    for part in ["<h1>Bravo on de_test</h1>", "1 rounds won, 1 lost", "demo_gototick 1780"] {
        assert!(page.contains(part), "{part}");
    }
    // Nothing is loaded from somewhere else.
    let links = page.matches("http").count();
    assert_eq!(links, page.matches("http://www.w3.org/2000/svg").count());
}
