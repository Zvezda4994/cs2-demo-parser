//! Commands that print the match model.

use crate::AnyResult;
use demo_analysis::model::PlayerId;
use demo_analysis::{Loader, Match};
use demo_output::data;
use std::io::{BufWriter, ErrorKind, Read, Write};
use std::path::Path;

/// How much of the file is read at a time. A whole demo has 300 MB.
const PIECE: usize = 1 << 20;

/// Loads a demo. A damaged file gives a warning and what could be read.
pub fn load(demo: &Path) -> AnyResult<Match> {
    let cant_read = |e| format!("can't read {}: {e}", demo.display());
    let mut file = std::fs::File::open(demo).map_err(cant_read)?;
    let mut loader = Loader::default();
    let mut piece = vec![0; PIECE];
    loop {
        match file.read(&mut piece) {
            Ok(0) => break,
            Ok(n) if !loader.push(&piece[..n]) => break,
            Ok(_) => {}
            Err(e) if e.kind() == ErrorKind::Interrupted => {}
            Err(e) => return Err(cant_read(e).into()),
        }
    }
    let (m, error) = loader.finish()?;
    if let Some(e) = error {
        eprintln!("warning: stopped early: {e}");
        eprintln!("warning: the output only covers the part before that");
    }
    Ok(m)
}

pub fn find_player(m: &Match, who: &str) -> AnyResult<PlayerId> {
    m.find_player(who).ok_or_else(|| {
        let names: Vec<&str> = m.players.iter().map(|p| p.name.as_str()).collect();
        format!("no player {who} in this demo. Players: {}", names.join(", ")).into()
    })
}

pub fn print_match(demo: &Path, player: Option<&str>) -> AnyResult {
    let mut m = load(demo)?;
    if let Some(who) = player {
        let id = find_player(&m, who)?;
        let some = Some(id);
        m.kills.retain(|k| k.attacker == some || k.victim == id || k.assister == some);
        m.damage.retain(|d| d.attacker == some || d.victim == id);
        m.blinds.retain(|b| b.attacker == some || b.victim == id);
        m.shots.retain(|s| s.player == id);
        m.grenades.retain(|g| g.player == id);
        for round in &mut m.rounds {
            for (i, p) in round.players.iter_mut().enumerate() {
                if i != id {
                    *p = None;
                }
            }
        }
    }
    let mut out = BufWriter::new(std::io::stdout().lock());
    serde_json::to_writer_pretty(&mut out, &m)?;
    writeln!(out)?;
    out.flush()?;
    Ok(())
}

pub fn print_ticks(demo: &Path, player: Option<&str>, every: i32) -> AnyResult {
    let m = load(demo)?;
    let only = player.map(|who| find_player(&m, who)).transpose()?;
    let mut out = BufWriter::new(std::io::stdout().lock());
    data::ticks(&m, only, every, &mut out)?;
    out.flush()?;
    Ok(())
}
