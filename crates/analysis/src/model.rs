//! Plain data about one match. No parser types and no logic beyond lookups.

use crate::weapon::{Grenade, Weapon};
use serde::{Serialize, Serializer};

/// Index into `Match::players`.
pub type PlayerId = usize;
pub type Vec3 = [f32; 3];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
pub enum Side {
    T,
    #[serde(rename = "CT")]
    Ct,
}

impl Side {
    pub fn from_team(team: u64) -> Option<Side> {
        match team {
            2 => Some(Side::T),
            3 => Some(Side::Ct),
            _ => None,
        }
    }

    pub fn other(self) -> Side {
        match self {
            Side::T => Side::Ct,
            Side::Ct => Side::T,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Side::T => "T",
            Side::Ct => "CT",
        }
    }
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct Match {
    pub map: String,
    pub build: i32,
    pub tick_rate: f32,
    pub last_tick: i32,
    pub players: Vec<Player>,
    pub rounds: Vec<Round>,
    pub kills: Vec<Kill>,
    pub damage: Vec<Damage>,
    pub shots: Vec<Shot>,
    pub grenades: Vec<Thrown>,
    pub blinds: Vec<Blind>,
    /// For each player, one record per tick they were alive, in tick order.
    #[serde(skip)]
    pub ticks: Vec<Vec<PlayerTick>>,
    /// Names of map areas. `PlayerTick::place` points into this.
    #[serde(skip)]
    pub places: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Player {
    #[serde(serialize_with = "as_string")]
    pub steam_id: u64,
    pub name: String,
}

/// Steam IDs are too large for JavaScript numbers, so they are JSON strings.
fn as_string<S: Serializer>(id: &u64, s: S) -> Result<S::Ok, S::Error> {
    s.collect_str(id)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum EndReason {
    BombExploded,
    BombDefused,
    /// All players of one side are dead.
    Elimination,
    TimeRanOut,
    Surrender,
    Other,
}

impl EndReason {
    /// The game's own numbers for why a round ended.
    pub fn from_id(id: i64) -> Self {
        match id {
            1 => EndReason::BombExploded,
            7 => EndReason::BombDefused,
            8 | 9 => EndReason::Elimination,
            12 => EndReason::TimeRanOut,
            17 | 18 => EndReason::Surrender,
            _ => EndReason::Other,
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct Round {
    /// Starts at 1.
    pub number: i32,
    /// Start of the freeze time.
    pub start_tick: i32,
    pub freeze_end_tick: i32,
    /// When the round was decided. Players can still move and die after this.
    pub end_tick: i32,
    /// Last tick before the next round starts.
    pub last_tick: i32,
    pub winner: Option<Side>,
    pub reason: EndReason,
    pub plant: Option<Plant>,
    /// By player. None if the player was not in this round.
    pub players: Vec<Option<RoundPlayer>>,
}

impl Round {
    pub fn side(&self, player: PlayerId) -> Option<Side> {
        self.players.get(player)?.as_ref().map(|p| p.side)
    }

    /// Between the end of the freeze time and the moment the round was decided.
    /// Someone who disconnects in the freeze time gets a death too, and that is not
    /// play. The last round of a cut-off demo was never decided, so nothing in it
    /// counts.
    pub fn in_play(&self, tick: i32) -> bool {
        (self.freeze_end_tick..=self.end_tick).contains(&tick)
    }

    /// Everyone on a side.
    pub fn team(&self, side: Side) -> impl Iterator<Item = PlayerId> + '_ {
        self.players
            .iter()
            .enumerate()
            .filter(move |(_, p)| p.as_ref().is_some_and(|p| p.side == side))
            .map(|(id, _)| id)
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct RoundPlayer {
    pub side: Side,
    /// Money at the start of the freeze time.
    pub start_money: i32,
    /// Money that is left when the buy time is over.
    pub money_left: i32,
    pub spent: i32,
    /// Value of everything carried at the end of the freeze time.
    pub equipment_value: i32,
    /// Best weapon when the freeze time ends.
    pub weapon: Weapon,
    pub armor: bool,
    pub helmet: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct Plant {
    pub tick: i32,
    pub player: Option<PlayerId>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Kill {
    pub tick: i32,
    /// Index into `Match::rounds`.
    pub round: usize,
    /// None for falling, the bomb and so on.
    pub attacker: Option<PlayerId>,
    pub victim: PlayerId,
    pub assister: Option<PlayerId>,
    pub flash_assist: bool,
    pub weapon: String,
    pub headshot: bool,
    pub wallbang: bool,
    pub through_smoke: bool,
    pub attacker_blind: bool,
    /// Attacker and victim are on the same side, or the same player.
    pub friendly: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Damage {
    pub tick: i32,
    pub round: usize,
    pub attacker: Option<PlayerId>,
    pub victim: PlayerId,
    pub weapon: String,
    /// Health that was really lost, so never more than the victim had left.
    pub health: i32,
    /// What the game reports, which can be more than the victim had left.
    pub raw: i32,
    pub hitgroup: i32,
    pub friendly: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Shot {
    pub tick: i32,
    pub round: usize,
    pub player: PlayerId,
    pub weapon: Weapon,
    /// Pitch and yaw of the shot.
    pub angles: [f32; 2],
    /// Total inaccuracy in radians, from the game.
    pub inaccuracy: f32,
    /// The part of it that comes from moving.
    pub inaccuracy_move: f32,
    /// The part of it that comes from being in the air.
    pub inaccuracy_air: f32,
    /// How far into the spray this bullet is. 0 for the first one.
    pub recoil_index: f32,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Thrown {
    pub kind: Grenade,
    pub player: PlayerId,
    pub round: usize,
    pub throw_tick: i32,
    pub throw_pos: Vec3,
    /// None if it never went off, for example because the round ended.
    pub effect_tick: Option<i32>,
    pub effect_pos: Option<Vec3>,
    /// The entity, to match it with events.
    #[serde(skip)]
    pub entity: usize,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Blind {
    pub tick: i32,
    pub round: usize,
    pub attacker: Option<PlayerId>,
    pub victim: PlayerId,
    pub seconds: f32,
    pub friendly: bool,
}

/// How many of each grenade a player carries, in the order of `Grenade::ALL`.
pub type Utility = [u8; 5];

/// Everything about a living player in one tick. There are over a million of
/// these per match, so the types are as small as they can be.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct PlayerTick {
    pub tick: i32,
    pub pos: Vec3,
    /// Units per second. Worked out from the positions.
    pub vel: Vec3,
    /// Up and down. Negative is up.
    pub pitch: f32,
    pub yaw: f32,
    /// Seconds until a flashbang has worn off.
    pub blind_left: f32,
    pub money: u16,
    pub equipment_value: u16,
    pub weapon: Weapon,
    pub place: u16,
    /// Bit n is set if player n has spotted this one.
    pub spotted_by: u16,
    pub health: u8,
    pub armor: u8,
    pub ammo: u8,
    pub utility: Utility,
    pub flags: Flags,
}

/// Yes or no facts, one bit each.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Flags(pub u8);

impl Flags {
    pub const HELMET: u8 = 1;
    pub const DEFUSER: u8 = 2;
    pub const SCOPED: u8 = 4;
    pub const WALKING: u8 = 8;
    pub const DUCKING: u8 = 16;
    pub const ON_GROUND: u8 = 32;
    pub const DEFUSING: u8 = 64;
    pub const HAS_BOMB: u8 = 128;

    pub fn set(&mut self, bit: u8, on: bool) {
        if on {
            self.0 |= bit;
        }
    }

    pub fn has(self, bit: u8) -> bool {
        self.0 & bit != 0
    }
}

impl PlayerTick {
    /// Horizontal speed in units per second.
    pub fn speed(&self) -> f32 {
        crate::math::hypot(self.vel[0], self.vel[1])
    }

    pub fn eye(&self) -> Vec3 {
        let height = if self.flags.has(Flags::DUCKING) { 46.0 } else { 64.0 };
        [self.pos[0], self.pos[1], self.pos[2] + height]
    }

    pub fn grenades(&self) -> impl Iterator<Item = (Grenade, u8)> + '_ {
        Grenade::ALL.into_iter().zip(self.utility).filter(|(_, n)| *n > 0)
    }
}

impl Match {
    /// The state of a player at a tick. None if they are dead or not there.
    pub fn at(&self, player: PlayerId, tick: i32) -> Option<&PlayerTick> {
        let ticks = self.ticks.get(player)?;
        ticks.binary_search_by_key(&tick, |t| t.tick).ok().map(|i| &ticks[i])
    }

    /// All records of a player with `from <= tick < to`.
    pub fn span(&self, player: PlayerId, from: i32, to: i32) -> &[PlayerTick] {
        let Some(ticks) = self.ticks.get(player) else { return &[] };
        let start = ticks.partition_point(|t| t.tick < from);
        let end = ticks.partition_point(|t| t.tick < to);
        ticks.get(start..end).unwrap_or(&[])
    }

    /// The last record before a tick, at most one second old. For someone who
    /// dies at `tick`, this is their state just before.
    pub fn before(&self, player: PlayerId, tick: i32) -> Option<&PlayerTick> {
        self.span(player, tick - self.ticks_in(1.0), tick).last()
    }

    pub fn ticks_in(&self, seconds: f32) -> i32 {
        (seconds * self.tick_rate).round() as i32
    }

    pub fn seconds(&self, ticks: i32) -> f32 {
        ticks as f32 / self.tick_rate
    }

    pub fn place(&self, t: &PlayerTick) -> &str {
        self.places.get(t.place as usize).map_or("", |p| p)
    }

    /// Finds a player by name (any case) or Steam ID.
    pub fn find_player(&self, who: &str) -> Option<PlayerId> {
        let id = who.parse::<u64>().ok();
        let lower = who.to_lowercase();
        self.players
            .iter()
            .position(|p| p.name.to_lowercase() == lower)
            .or_else(|| self.players.iter().position(|p| Some(p.steam_id) == id))
    }
}

pub fn distance(a: Vec3, b: Vec3) -> f32 {
    let d = [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
    (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Match {
        let row = |tick| PlayerTick { tick, ..Default::default() };
        Match {
            tick_rate: 64.0,
            players: vec![Player { steam_id: 99, name: "ZveZda".into() }],
            ticks: vec![vec![row(10), row(11), row(12), row(500)]],
            ..Default::default()
        }
    }

    #[test]
    fn tick_lookups() {
        let m = sample();
        assert_eq!(m.at(0, 11).map(|t| t.tick), Some(11));
        assert!(m.at(0, 13).is_none());
        assert!(m.at(7, 11).is_none());
        assert_eq!(m.span(0, 11, 500).len(), 2);
        assert_eq!(m.before(0, 12).map(|t| t.tick), Some(11));
        assert!(m.before(0, 400).is_none());
    }

    #[test]
    fn players_are_found_in_any_case() {
        let m = sample();
        assert_eq!(m.find_player("zvezda"), Some(0));
        assert_eq!(m.find_player("99"), Some(0));
        assert_eq!(m.find_player("other"), None);
    }

    #[test]
    fn a_tick_record_stays_small() {
        assert!(std::mem::size_of::<PlayerTick>() <= 64);
    }
}
