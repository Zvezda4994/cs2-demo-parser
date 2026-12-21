//! Commands that print the match model.

use crate::AnyResult;
use demo_analysis::model::{Flags, PlayerId};
use demo_analysis::Match;
use std::io::{BufWriter, Write};
use std::path::Path;

/// Loads a demo. A damaged file gives a warning and what could be read.
pub fn load(demo: &Path) -> AnyResult<Match> {
    let data = std::fs::read(demo).map_err(|e| format!("can't read {}: {e}", demo.display()))?;
    let (m, error) = demo_analysis::load(&data)?;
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
    let every = every.max(1);
    let mut out = BufWriter::new(std::io::stdout().lock());
    writeln!(
        out,
        "tick,steam_id,x,y,z,vel_x,vel_y,vel_z,pitch,yaw,health,armor,helmet,defuser,weapon,weapon_id,ammo,\
         flash,smoke,he,fire,decoy,money,equipment_value,blind_left,scoped,walking,ducking,\
         on_ground,has_bomb,spotted_by,place"
    )?;
    for (id, rows) in m.ticks.iter().enumerate() {
        if only.is_some_and(|o| o != id) {
            continue;
        }
        let steam_id = m.players[id].steam_id;
        for t in rows.iter().filter(|t| t.tick % every == 0) {
            let [x, y, z] = t.pos;
            let [vx, vy, vz] = t.vel;
            let f = |bit| u8::from(t.flags.has(bit));
            let [flash, smoke, he, fire, decoy] = t.utility;
            writeln!(
                out,
                "{},{steam_id},{x:.3},{y:.3},{z:.3},{vx:.2},{vy:.2},{vz:.2},{:.3},{:.3},{},{},{},{},\
                 {},{},{},{flash},{smoke},{he},{fire},{decoy},{},{},{:.2},{},{},{},{},{},{},{}",
                t.tick,
                t.pitch,
                t.yaw,
                t.health,
                t.armor,
                f(Flags::HELMET),
                f(Flags::DEFUSER),
                t.weapon.name(),
                t.weapon.0,
                t.ammo,
                t.money,
                t.equipment_value,
                t.blind_left,
                f(Flags::SCOPED),
                f(Flags::WALKING),
                f(Flags::DUCKING),
                f(Flags::ON_GROUND),
                f(Flags::HAS_BOMB),
                t.spotted_by,
                m.place(t),
            )?;
        }
    }
    out.flush()?;
    Ok(())
}
