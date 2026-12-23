//! The state behind the exported functions, without any WebAssembly in it, so that
//! normal tests can use it.

use demo_analysis::heatmap::{Heatmap, What};
use demo_analysis::model::{PlayerId, Side};
use demo_analysis::{stats, Loader, Match};
use demo_output::{data, report};
use serde_json::json;

#[derive(Default)]
pub struct App {
    input: Vec<u8>,
    loader: Loader,
    m: Option<Match>,
    pub output: Vec<u8>,
}

impl App {
    pub fn input(&mut self, size: usize) -> &mut [u8] {
        self.input.resize(size, 0);
        &mut self.input
    }

    pub fn push(&mut self, size: usize) -> bool {
        // The page could ask for more than it wrote. Then take what is there.
        let size = size.min(self.input.len());
        self.loader.push(&self.input[..size])
    }

    pub fn finish(&mut self) -> bool {
        // Not needed any more, and the review needs some memory.
        self.input = Vec::new();
        match std::mem::take(&mut self.loader).finish() {
            Ok((m, warning)) => {
                self.output = summary(&m, warning.map(|e| e.to_string())).into_bytes();
                self.m = Some(m);
                true
            }
            Err(e) => {
                self.output = e.to_string().into_bytes();
                self.m = None;
                false
            }
        }
    }

    fn with_player(&mut self, player: PlayerId, f: impl FnOnce(&Match) -> Vec<u8>) -> bool {
        // Free the old text before the new one is built.
        self.output = Vec::new();
        let Some(m) = self.m.as_ref().filter(|m| player < m.players.len()) else { return false };
        self.output = f(m);
        true
    }

    pub fn report(&mut self, player: PlayerId) -> bool {
        self.with_player(player, |m| report::body(m, player).into_bytes())
    }

    /// What the commands `match`, `stats`, `review`, `usage` and `heatmap` print.
    pub fn data(&mut self, player: PlayerId) -> bool {
        self.with_player(player, |m| {
            let all = stats::compute(m, |_, _| true);
            let usage = |side| {
                let (mine, others) = data::usage(m, player, side);
                json!({ "mine": mine, "others": others })
            };
            let heatmaps: Vec<_> = [What::Time, What::Kills, What::Deaths, What::Utility]
                .into_iter()
                .map(|what| {
                    let mut map = Heatmap::default();
                    map.add(m, player, what, None);
                    data::heatmap(&map, &m.map, 1, what)
                })
                .collect();
            json!({
                "match": m,
                "stats": data::stats(m, &all, &data::by_adr(&all, None)),
                "reviews": data::reviews(m),
                "usage": { "both": usage(None), "t": usage(Some(Side::T)), "ct": usage(Some(Side::Ct)) },
                "heatmaps": heatmaps,
            })
            .to_string()
            .into_bytes()
        })
    }

    pub fn ticks(&mut self, player: PlayerId, every: i32) -> bool {
        self.with_player(player, |m| {
            let mut out = Vec::new();
            // Writing to a Vec can't fail.
            let _ = data::ticks(m, Some(player), every, &mut out);
            out
        })
    }
}

/// What the page needs to let someone pick a player.
fn summary(m: &Match, warning: Option<String>) -> String {
    let all = stats::compute(m, |_, _| true);
    let players: Vec<_> = data::by_adr(&all, None)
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
    .to_string()
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use serde_json::Value as Json;

    fn send(app: &mut App, file: &[u8], piece: usize) -> bool {
        for bytes in file.chunks(piece) {
            app.input(bytes.len()).copy_from_slice(bytes);
            if !app.push(bytes.len()) {
                break;
            }
        }
        app.finish()
    }

    fn text(app: &App) -> &str {
        std::str::from_utf8(&app.output).unwrap()
    }

    #[test]
    fn from_the_file_to_the_report() {
        let mut app = App::default();
        assert!(send(&mut app, &test_demo::match_file(), 1000));
        let info: Json = serde_json::from_str(text(&app)).unwrap();
        assert_eq!((&info["map"], &info["rounds"]), (&"de_test".into(), &2.into()));
        assert_eq!(info["players"].as_array().unwrap().len(), 4);
        assert!(info["warning"].is_null());

        assert!(app.report(1));
        assert!(text(&app).starts_with("<h1>Bravo on de_test</h1>"));
        assert!(app.data(1));
        let data: Json = serde_json::from_str(text(&app)).unwrap();
        assert_eq!(data["match"]["kills"].as_array().unwrap().len(), 5);
        assert!(app.ticks(1, 1));
        assert!(text(&app).lines().count() > 100);
        assert!(!app.report(4) && app.output.is_empty());
    }

    #[test]
    fn wrong_and_damaged_files() {
        let mut app = App::default();
        assert!(!app.report(0));
        assert!(!send(&mut app, b"This is a text file and not a demo.", 10));
        assert!(text(&app).contains("not a CS2 demo"));

        let file = test_demo::match_file();
        assert!(send(&mut app, &file[..file.len() / 2], 1000));
        let info: Json = serde_json::from_str(text(&app)).unwrap();
        assert!(info["warning"].is_string());

        // The next file starts from zero.
        assert!(send(&mut app, &file, 1000));
        let info: Json = serde_json::from_str(text(&app)).unwrap();
        assert!(info["warning"].is_null());
        // A size that is larger than the buffer is no problem.
        app.input(10);
        app.push(1000);
    }
}
