//! Builds small matches by hand, so that the rules can be tested without demos.

use crate::model::*;
use crate::weapon::{Grenade, Weapon};

pub const TICK_RATE: f32 = 64.0;

/// Rounds have a fixed length. Times are in seconds after the freeze time.
/// Players stand still at (0, 0, 0) unless a test changes their records.
pub struct Builder {
    sides: Vec<Side>,
    pub m: Match,
}

impl Builder {
    pub const ROUND_SECONDS: f32 = 60.0;

    pub fn new(sides: &[Side]) -> Self {
        let players = (0..sides.len())
            .map(|i| Player { steam_id: i as u64 + 1, name: format!("p{i}") })
            .collect();
        let m = Match {
            tick_rate: TICK_RATE,
            players,
            places: vec![String::new()],
            ..Default::default()
        };
        Builder { sides: sides.to_vec(), m }
    }

    /// Starts a new round that `winner` will win.
    pub fn round(&mut self, winner: Side) -> &mut Self {
        let start = self.m.rounds.last().map_or(0, |r| r.last_tick + 1);
        let last = start + (Self::ROUND_SECONDS * TICK_RATE) as i32;
        let player = |side| RoundPlayer {
            side,
            start_money: 5000,
            money_left: 1000,
            spent: 4000,
            equipment_value: 4500,
            weapon: Weapon(7),
            armor: true,
            helmet: true,
        };
        self.m.rounds.push(Round {
            number: self.m.rounds.len() as i32 + 1,
            start_tick: start,
            freeze_end_tick: start,
            end_tick: last - 1,
            last_tick: last,
            winner: Some(winner),
            reason: EndReason::Elimination,
            plant: None,
            players: self.sides.iter().map(|&s| Some(player(s))).collect(),
        });
        self
    }

    pub fn tick(&self, seconds: f32) -> i32 {
        self.current().start_tick + (seconds * TICK_RATE) as i32
    }

    fn current(&self) -> &Round {
        &self.m.rounds[self.m.rounds.len() - 1]
    }

    pub fn end_at(&mut self, seconds: f32) -> &mut Self {
        let tick = self.tick(seconds);
        let last = self.m.rounds.len() - 1;
        self.m.rounds[last].end_tick = tick;
        self
    }

    pub fn kill(&mut self, seconds: f32, attacker: PlayerId, victim: PlayerId) -> &mut Self {
        self.m.kills.push(Kill {
            tick: self.tick(seconds),
            round: self.m.rounds.len() - 1,
            attacker: Some(attacker),
            victim,
            assister: None,
            flash_assist: false,
            weapon: "ak47".into(),
            headshot: false,
            wallbang: false,
            through_smoke: false,
            attacker_blind: false,
            friendly: self.sides[attacker] == self.sides[victim],
        });
        self
    }

    pub fn damage(
        &mut self,
        seconds: f32,
        attacker: PlayerId,
        victim: PlayerId,
        health: i32,
        weapon: &str,
    ) -> &mut Self {
        self.m.damage.push(Damage {
            tick: self.tick(seconds),
            round: self.m.rounds.len() - 1,
            attacker: Some(attacker),
            victim,
            weapon: weapon.into(),
            health,
            raw: health,
            hitgroup: 2,
            friendly: self.sides[attacker] == self.sides[victim],
        });
        self
    }

    /// Adds an assist to the last kill.
    pub fn assist(&mut self, player: PlayerId) -> &mut Self {
        if let Some(k) = self.m.kills.last_mut() {
            k.assister = Some(player);
        }
        self
    }

    pub fn grenade(
        &mut self,
        seconds: f32,
        player: PlayerId,
        kind: Grenade,
        effect: Option<f32>,
    ) -> &mut Self {
        self.m.grenades.push(Thrown {
            kind,
            player,
            round: self.m.rounds.len() - 1,
            throw_tick: self.tick(seconds),
            throw_pos: [0.0; 3],
            effect_tick: effect.map(|s| self.tick(s)),
            effect_pos: effect.map(|_| [0.0; 3]),
            entity: 0,
        });
        self
    }

    /// Fills in the tick records: everyone is alive until their death.
    pub fn build(&self) -> Match {
        self.build_with(|_, _| {})
    }

    /// Same, but `change` can edit each record.
    pub fn build_with(&self, change: impl Fn(PlayerId, &mut PlayerTick)) -> Match {
        let mut m = self.m.clone();
        m.last_tick = m.rounds.last().map_or(0, |r| r.last_tick);
        for player in 0..self.sides.len() {
            let mut rows = Vec::new();
            for (i, r) in m.rounds.iter().enumerate() {
                let death = m
                    .kills
                    .iter()
                    .find(|k| k.round == i && k.victim == player)
                    .map_or(r.last_tick + 1, |k| k.tick);
                for tick in r.start_tick..death {
                    let mut row = PlayerTick {
                        tick,
                        health: 100,
                        armor: 100,
                        weapon: Weapon(7),
                        flags: Flags(Flags::ON_GROUND),
                        ..Default::default()
                    };
                    change(player, &mut row);
                    rows.push(row);
                }
            }
            m.ticks.push(rows);
        }
        m
    }
}
