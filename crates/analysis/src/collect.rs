//! Builds a `Match` while the parser runs over a demo.

use crate::model::*;
use crate::weapon::{Grenade, Weapon};
use demo_parser::entity::Entity;
use demo_parser::proto::{CMsgTeFireBullets, ECsgoGameEvents};
use demo_parser::{
    DemoParser, DemoState, DemoStream, EntityChange, FieldPath, GameEvent, ParseError, Value,
    Visitor,
};
use prost::Message;
use std::collections::HashMap;

const FIRE_BULLETS: i32 = ECsgoGameEvents::GeFireBulletsId as i32;
const SLOTS: usize = 64;
/// Faster than anyone can move, so a jump in position this big is a teleport.
const MAX_SPEED: f32 = 3500.0;
/// `m_iAmmo` counts grenades at these indexes, in the order of `Grenade::ALL`.
const GRENADE_AMMO: [usize; 5] = [14, 15, 13, 16, 17];
/// Limit for the tick records of all players, about 500 MB. My longest demo has
/// 1.4 million. An empty packet is only a few bytes, so without this a broken file
/// could use up the memory.
const MAX_ROWS: usize = 1 << 23;
/// Bit of `m_fFlags` that says a player stands on something.
const FL_ONGROUND: u64 = 1;

/// Parses a demo. If the file is damaged, the match up to that point is returned
/// together with the error.
pub fn load(data: &[u8]) -> demo_parser::Result<(Match, Option<ParseError>)> {
    let mut parser = DemoParser::new(data)?;
    let mut collector = Collector::default();
    let error = loop {
        match parser.step(&mut collector) {
            Ok(true) if collector.rows > MAX_ROWS => break Some(too_many_rows()),
            Ok(true) => {}
            Ok(false) => break None,
            Err(e) => break Some(e),
        }
    };
    Ok((collector.finish(parser.state()), error))
}

fn too_many_rows() -> ParseError {
    ParseError::TooLarge("number of tick records", MAX_ROWS as u64)
}

/// Does the same as `load` for a file that comes in pieces, so that it never has to
/// be in memory as a whole. The browser version uses this.
#[derive(Default)]
pub struct Loader {
    stream: DemoStream,
    collector: Collector,
    error: Option<ParseError>,
}

impl Loader {
    /// Takes the next bytes of the file. Returns false if there is no point in
    /// sending more.
    pub fn push(&mut self, bytes: &[u8]) -> bool {
        if self.error.is_none() {
            self.error = self.stream.push(bytes, &mut self.collector).err();
        }
        if self.error.is_none() && self.collector.rows > MAX_ROWS {
            self.error = Some(too_many_rows());
        }
        self.error.is_none()
    }

    pub fn finish(mut self) -> demo_parser::Result<(Match, Option<ParseError>)> {
        let error = self.error.take().or_else(|| self.stream.finish().err());
        match error {
            Some(e @ ParseError::BadMagic) => Err(e),
            Some(e @ ParseError::UnexpectedEof("the file header")) => Err(e),
            error => Ok((self.collector.finish(self.stream.state()), error)),
        }
    }
}

/// Looks up field paths by name, once per class.
macro_rules! paths {
    ($(#[$doc:meta])* $name:ident { $($field:ident: $path:expr),* $(,)? }) => {
        $(#[$doc])*
        struct $name { $($field: Option<FieldPath>,)* }
        impl $name {
            fn new(state: &DemoState, class_id: usize) -> Option<Self> {
                let serializer = state.classes.get(class_id)?.serializer;
                Some($name { $($field: state.schema.path(serializer, $path),)* })
            }
        }
    };
}

paths!(ControllerPaths {
    pawn: "m_hPlayerPawn",
    team: "m_iTeamNum",
    money: "m_pInGameMoneyServices.m_iAccount",
    spent: "m_pInGameMoneyServices.m_iCashSpentThisRound",
});

paths!(PawnPaths {
    life_state: "m_lifeState",
    health: "m_iHealth",
    armor: "m_ArmorValue",
    helmet: "m_pItemServices.m_bHasHelmet",
    defuser: "m_pItemServices.m_bHasDefuser",
    angles: "m_angEyeAngles",
    cell_x: "CBodyComponent.m_cellX",
    cell_y: "CBodyComponent.m_cellY",
    cell_z: "CBodyComponent.m_cellZ",
    x: "CBodyComponent.m_vecX",
    y: "CBodyComponent.m_vecY",
    z: "CBodyComponent.m_vecZ",
    flags: "m_fFlags",
    duck: "m_pMovementServices.m_flDuckAmount",
    walking: "m_bIsWalking",
    scoped: "m_bIsScoped",
    defusing: "m_bIsDefusing",
    place: "m_szLastPlaceName",
    active_weapon: "m_pWeaponServices.m_hActiveWeapon",
    weapons: "m_pWeaponServices.m_hMyWeapons",
    ammo: "m_pWeaponServices.m_iAmmo",
    equipment: "m_unCurrentEquipmentValue",
    freeze_equipment: "m_unFreezetimeEndEquipmentValue",
    spotted_low: "m_bSpottedByMask.0",
    spotted_high: "m_bSpottedByMask.1",
});

paths!(WeaponPaths { id: "m_iItemDefinitionIndex", clip: "m_iClip1" });

paths!(ProjectilePaths {
    thrower: "m_hThrower",
    cell_x: "CBodyComponent.m_cellX",
    cell_y: "CBodyComponent.m_cellY",
    cell_z: "CBodyComponent.m_cellZ",
    x: "CBodyComponent.m_vecX",
    y: "CBodyComponent.m_vecY",
    z: "CBodyComponent.m_vecZ",
});

paths!(RulesPaths {
    warmup: "m_pGameRules.m_bWarmupPeriod",
    freeze: "m_pGameRules.m_bFreezePeriod",
    rounds_played: "m_pGameRules.m_totalRoundsPlayed",
    win_status: "m_pGameRules.m_iRoundWinStatus",
    win_reason: "m_pGameRules.m_eRoundWinReason",
});

fn int(entity: &Entity, path: &Option<FieldPath>) -> Option<u64> {
    entity.get(path.as_ref()?)?.as_u64()
}

fn float(entity: &Entity, path: &Option<FieldPath>) -> Option<f32> {
    entity.get(path.as_ref()?)?.as_f32()
}

/// A position is a cell of 512 units plus an offset from its corner.
fn position(
    entity: &Entity,
    cells: [&Option<FieldPath>; 3],
    offs: [&Option<FieldPath>; 3],
) -> Option<Vec3> {
    let mut out = [0.0; 3];
    for ((out, cell), offset) in out.iter_mut().zip(cells).zip(offs) {
        *out = int(entity, cell)? as f32 * 512.0 - 16384.0 + float(entity, offset)?;
    }
    Some(out)
}

/// What the game rules entity says in one tick.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
struct Rules {
    warmup: bool,
    freeze: bool,
    rounds_played: i32,
    win_status: u64,
    win_reason: i64,
}

#[derive(Default)]
struct Collector {
    out: Match,
    /// Player slot of the server to `PlayerId`.
    slots: Vec<Option<PlayerId>>,
    /// Entity index of a pawn to its player, updated every tick.
    pawns: Vec<(usize, PlayerId)>,
    /// Tick at which the player can see again.
    blind_until: Vec<f32>,
    place_ids: HashMap<String, u16>,

    controller_class: Option<(usize, ControllerPaths)>,
    pawn_class: Option<(usize, PawnPaths)>,
    rules_class: Option<(usize, RulesPaths)>,
    rules_entity: Option<usize>,
    /// By class id. The outer None means not looked up yet.
    weapon_paths: Vec<Option<Option<WeaponPaths>>>,
    projectile_paths: HashMap<usize, Option<(Grenade, ProjectilePaths)>>,

    rules: Rules,
    buy_time: bool,
    /// How many tick records were added.
    rows: usize,
}

fn class_id(state: &DemoState, name: &str) -> Option<usize> {
    state.classes.iter().position(|c| c.name == name)
}

impl Collector {
    /// Index of the round that is going on, if the match has started.
    fn round(&self) -> Option<usize> {
        self.out.rounds.len().checked_sub(1)
    }

    fn pawn_owner(&self, entity: usize) -> Option<PlayerId> {
        self.pawns.iter().find(|(pawn, _)| *pawn == entity).map(|(_, player)| *player)
    }

    fn find_classes(&mut self, state: &DemoState) {
        if self.controller_class.is_some() || state.classes.is_empty() {
            return;
        }
        let find = |name| class_id(state, name);
        self.controller_class =
            find("CCSPlayerController").and_then(|id| Some((id, ControllerPaths::new(state, id)?)));
        self.pawn_class =
            find("CCSPlayerPawn").and_then(|id| Some((id, PawnPaths::new(state, id)?)));
        self.rules_class =
            find("CCSGameRulesProxy").and_then(|id| Some((id, RulesPaths::new(state, id)?)));
    }

    fn player_in_slot(&mut self, state: &DemoState, slot: usize) -> Option<PlayerId> {
        if let Some(id) = self.slots.get(slot).copied().flatten() {
            return Some(id);
        }
        let info = state.players.get(&slot).filter(|p| !p.ishltv())?;
        // Someone who reconnects can get a new slot, so look for them first.
        // Bots all have the id 0.
        let steam_id = info.xuid();
        let name = String::from_utf8_lossy(info.name()).into_owned();
        let known = self
            .out
            .players
            .iter()
            .position(|p| p.steam_id == steam_id && (steam_id != 0 || p.name == name));
        let id = known.unwrap_or_else(|| {
            self.out.players.push(Player { steam_id, name });
            self.out.ticks.push(Vec::new());
            self.blind_until.push(0.0);
            self.out.players.len() - 1
        });
        self.slots.resize(SLOTS, None);
        self.slots[slot] = Some(id);
        Some(id)
    }

    fn event_player(
        &mut self,
        state: &DemoState,
        event: &GameEvent,
        key: &str,
    ) -> Option<PlayerId> {
        self.player_in_slot(state, event.player(key)?)
    }

    fn read_rules(&mut self, state: &DemoState) -> Option<Rules> {
        let (class, paths) = self.rules_class.as_ref()?;
        let is_rules = |e: &&Entity| e.class_id == *class;
        let entity = self
            .rules_entity
            .and_then(|i| state.entities.get(i))
            .filter(is_rules)
            .or_else(|| state.entities.iter().find(is_rules))?;
        self.rules_entity = Some(entity.index);
        Some(Rules {
            warmup: int(entity, &paths.warmup) == Some(1),
            freeze: int(entity, &paths.freeze) == Some(1),
            rounds_played: int(entity, &paths.rounds_played).unwrap_or(0) as i32,
            win_status: int(entity, &paths.win_status).unwrap_or(0),
            win_reason: int(entity, &paths.win_reason).unwrap_or(0) as i64,
        })
    }

    fn update_round(&mut self, state: &DemoState) {
        let Some(new) = self.read_rules(state) else { return };
        let old = std::mem::replace(&mut self.rules, new);
        if new.warmup {
            return;
        }
        // When the match is over the game also turns on the freeze, but then the
        // last round already has a winner.
        let before_round = |r: &Rules| r.freeze && r.win_status == 0 && !r.warmup;
        if before_round(&new) && !before_round(&old) {
            self.start_round(new.rounds_played + 1, state.tick);
        }
        let Some(round) = self.out.rounds.last_mut() else { return };
        if old.freeze && !new.freeze {
            round.freeze_end_tick = state.tick;
            self.buy_time = true;
        }
        // The round is over when the status goes from 0 to the winning team.
        if new.win_status != 0 && old.win_status == 0 {
            round.end_tick = state.tick;
            round.winner = Side::from_team(new.win_status);
            round.reason = EndReason::from_id(new.win_reason);
        }
    }

    fn start_round(&mut self, number: i32, tick: i32) {
        // If the score went back (restart or loaded backup), the old rounds from
        // here on don't count any more.
        if let Some(first) = self.out.rounds.iter().position(|r| r.number >= number) {
            self.drop_rounds(first);
        }
        if let Some(last) = self.out.rounds.last_mut() {
            last.last_tick = tick - 1;
        }
        self.out.rounds.push(Round {
            number,
            start_tick: tick,
            freeze_end_tick: tick,
            end_tick: tick,
            last_tick: tick,
            winner: None,
            reason: EndReason::Other,
            plant: None,
            players: Vec::new(),
        });
        self.buy_time = false;
    }

    fn drop_rounds(&mut self, first: usize) {
        self.out.rounds.truncate(first);
        self.out.kills.retain(|x| x.round < first);
        self.out.damage.retain(|x| x.round < first);
        self.out.shots.retain(|x| x.round < first);
        self.out.grenades.retain(|x| x.round < first);
        self.out.blinds.retain(|x| x.round < first);
    }

    fn place(&mut self, player: PlayerId, name: &str) -> u16 {
        // Usually it is the same place as in the last tick.
        if let Some(last) = self.out.ticks[player].last() {
            if self.out.places.get(last.place as usize).is_some_and(|p| p == name) {
                return last.place;
            }
        }
        if let Some(&id) = self.place_ids.get(name) {
            return id;
        }
        let id = self.out.places.len().min(u16::MAX as usize) as u16;
        self.out.places.push(name.to_string());
        self.place_ids.insert(name.to_string(), id);
        id
    }

    fn weapon(&mut self, state: &DemoState, handle: Option<u64>) -> Option<(Weapon, u8)> {
        let entity = state.entities.by_handle(handle?)?;
        if entity.class_id >= self.weapon_paths.len() {
            self.weapon_paths.resize_with(state.classes.len(), || None);
        }
        let paths = self
            .weapon_paths
            .get_mut(entity.class_id)?
            .get_or_insert_with(|| WeaponPaths::new(state, entity.class_id))
            .as_ref()?;
        let id = int(entity, &paths.id)? as u16;
        let clip = int(entity, &paths.clip).map_or(0, |v| (v as i64).clamp(0, 255));
        Some((Weapon(id), clip as u8))
    }

    fn update_player(&mut self, state: &DemoState, slot: usize) -> Option<()> {
        let controller = state.entities.get(slot + 1)?;
        let (class, paths) = self.controller_class.as_ref()?;
        if controller.class_id != *class {
            return None;
        }
        let side = Side::from_team(int(controller, &paths.team)?)?;
        let pawn = state.entities.by_handle(int(controller, &paths.pawn)?)?;
        let money = int(controller, &paths.money).unwrap_or(0) as i32;
        let spent = int(controller, &paths.spent).unwrap_or(0) as i32;
        let player = self.player_in_slot(state, slot)?;
        if self.pawn_class.as_ref()?.0 != pawn.class_id {
            return None;
        }
        self.pawns.push((pawn.index, player));

        // First everything that needs only the pawn, then the rest.
        let (_, p) = self.pawn_class.as_ref()?;
        let health = int(pawn, &p.health)? as i64;
        let alive = int(pawn, &p.life_state) == Some(0) && health > 0;
        let mut row = PlayerTick {
            tick: state.tick,
            pos: position(pawn, [&p.cell_x, &p.cell_y, &p.cell_z], [&p.x, &p.y, &p.z])?,
            health: health.clamp(0, 255) as u8,
            armor: int(pawn, &p.armor).unwrap_or(0).min(255) as u8,
            money: money.clamp(0, u16::MAX.into()) as u16,
            equipment_value: int(pawn, &p.equipment).unwrap_or(0) as u16,
            ..Default::default()
        };
        if let Some([pitch, yaw, _]) = p.angles.as_ref().and_then(|a| pawn.get(a)?.as_vec3()) {
            row.pitch = pitch;
            row.yaw = yaw;
        }
        row.flags.set(Flags::HELMET, int(pawn, &p.helmet) == Some(1));
        row.flags.set(Flags::DEFUSER, int(pawn, &p.defuser) == Some(1));
        row.flags.set(Flags::SCOPED, int(pawn, &p.scoped) == Some(1));
        row.flags.set(Flags::WALKING, int(pawn, &p.walking) == Some(1));
        row.flags.set(Flags::DEFUSING, int(pawn, &p.defusing) == Some(1));
        row.flags.set(Flags::DUCKING, float(pawn, &p.duck).unwrap_or(0.0) > 0.5);
        row.flags.set(Flags::ON_GROUND, int(pawn, &p.flags).unwrap_or(0) & FL_ONGROUND != 0);
        if let Some(ammo) = &p.ammo {
            for (index, value) in pawn.list(ammo).enumerate() {
                if let Some(kind) = GRENADE_AMMO.iter().position(|&i| i == index) {
                    row.utility[kind] = value.and_then(Value::as_u64).unwrap_or(0) as u8;
                }
            }
        }
        let mut spotted = int(pawn, &p.spotted_low).unwrap_or(0) & 0xFFFF_FFFF
            | int(pawn, &p.spotted_high).unwrap_or(0) << 32;
        let place = p.place.as_ref().and_then(|a| pawn.get(a)?.as_str()).unwrap_or("");
        let active = int(pawn, &p.active_weapon);
        let freeze_equipment = int(pawn, &p.freeze_equipment).unwrap_or(0) as i32;
        let weapons = p.weapons;

        row.place = self.place(player, place);
        if let Some((weapon, clip)) = self.weapon(state, active) {
            row.weapon = weapon;
            row.ammo = clip;
        }
        while spotted != 0 {
            let bit = spotted.trailing_zeros() as usize;
            spotted &= spotted - 1;
            if let Some(by) = self.slots.get(bit).copied().flatten().filter(|&by| by < 16) {
                row.spotted_by |= 1 << by;
            }
        }
        row.blind_left =
            ((self.blind_until[player] - state.tick as f32) * state.tick_interval).max(0.0);

        let mut best = Weapon::default();
        for handle in weapons.iter().flat_map(|path| pawn.list(path)) {
            let handle = handle.and_then(Value::as_u64);
            let Some((weapon, _)) = self.weapon(state, handle) else { continue };
            row.flags.set(Flags::HAS_BOMB, weapon.name() == "c4");
            if weapon.is_primary() || (weapon.is_gun() && !best.is_primary()) {
                best = weapon;
            }
        }
        self.update_economy(state.tick, player, side, money, spent, freeze_equipment, best, &row);

        if alive && !self.rules.warmup && self.round().is_some() {
            self.push_row(player, row, state.tick_interval);
        }
        Some(())
    }

    /// Keeps the economy numbers of the current round up to date.
    #[allow(clippy::too_many_arguments)]
    fn update_economy(
        &mut self,
        tick: i32,
        player: PlayerId,
        side: Side,
        money: i32,
        spent: i32,
        equipment: i32,
        weapon: Weapon,
        row: &PlayerTick,
    ) {
        let (freeze, buy_time) = (self.rules.freeze, self.buy_time);
        let Some(round) = self.out.rounds.last_mut() else { return };
        if round.players.len() <= player {
            round.players.resize(player + 1, None);
        }
        let entry = &mut round.players[player];
        if entry.is_none() && freeze {
            *entry = Some(RoundPlayer {
                side,
                start_money: money + spent,
                money_left: money,
                spent,
                equipment_value: 0,
                weapon,
                armor: false,
                helmet: false,
            });
        }
        let Some(entry) = entry else { return };
        if freeze || tick == round.freeze_end_tick {
            entry.side = side;
            entry.weapon = weapon;
            entry.armor = row.armor > 0;
            entry.helmet = row.flags.has(Flags::HELMET);
        }
        if tick == round.freeze_end_tick {
            entry.equipment_value = equipment;
        }
        // Buying is still possible for some seconds after the freeze time.
        if freeze || buy_time {
            entry.money_left = money;
            entry.spent = spent;
        }
    }

    fn push_row(&mut self, player: PlayerId, mut row: PlayerTick, tick_interval: f32) {
        self.rows += 1;
        // The caller stops with an error, but maybe not in this very tick.
        if self.rows > MAX_ROWS {
            return;
        }
        let rows = &mut self.out.ticks[player];
        // The same tick twice, or a jump back in time after a backup.
        while rows.last().is_some_and(|r| r.tick >= row.tick) {
            rows.pop();
        }
        if let Some(last) = rows.last() {
            let ticks = row.tick - last.tick;
            if ticks <= 4 {
                let seconds = ticks as f32 * tick_interval;
                let vel = [0, 1, 2].map(|i| (row.pos[i] - last.pos[i]) / seconds);
                if distance(vel, [0.0; 3]) < MAX_SPEED {
                    row.vel = vel;
                }
            }
        }
        rows.push(row);
    }

    /// `player_hurt` names some weapons after the one they are a variant of, for
    /// example hkp2000 for a USP. The attacker's hands tell which one it is.
    fn hurt_weapon(&self, name: &str, attacker: Option<PlayerId>) -> String {
        const VARIANTS: [(&str, &str); 5] = [
            ("hkp2000", "usp_silencer"),
            ("m4a1", "m4a1_silencer"),
            ("p250", "cz75a"),
            ("deagle", "revolver"),
            ("mp7", "mp5sd"),
        ];
        let held = attacker.and_then(|a| self.out.ticks[a].last()).map_or("", |t| t.weapon.name());
        let variant = VARIANTS.iter().find(|(base, variant)| *base == name && *variant == held);
        variant.map_or(name, |(_, variant)| variant).to_string()
    }

    fn is_friendly(&self, round: usize, a: Option<PlayerId>, b: PlayerId) -> bool {
        let round = &self.out.rounds[round];
        a.is_some_and(|a| a == b || round.side(a).is_some() && round.side(a) == round.side(b))
    }
}

impl Visitor for Collector {
    fn wanted_messages(&self) -> &[i32] {
        &[FIRE_BULLETS]
    }

    fn message(&mut self, state: &DemoState, _: i32, data: &[u8]) {
        let (Some(round), Ok(msg)) = (self.round(), CMsgTeFireBullets::decode(data)) else {
            return;
        };
        let Some(pawn) = state.entities.by_handle(msg.player().into()) else { return };
        let Some(player) = self.pawn_owner(pawn.index) else { return };
        if self.rules.warmup {
            return;
        }
        let angles = msg.angles.unwrap_or_default();
        let extra = msg.extra.unwrap_or_default();
        self.out.shots.push(Shot {
            tick: state.tick,
            round,
            player,
            weapon: Weapon(msg.item_def_index() as u16),
            angles: [angles.x(), angles.y()],
            inaccuracy: msg.inaccuracy(),
            inaccuracy_move: extra.inaccuracy_move(),
            inaccuracy_air: extra.inaccuracy_air(),
            recoil_index: msg.recoil_index(),
        });
    }

    fn entity(&mut self, state: &DemoState, change: &EntityChange) {
        let (entity, deleted) = match change {
            EntityChange::Updated(_) => return,
            EntityChange::Created(i) => match state.entities.get(*i) {
                Some(entity) => (entity, false),
                None => return,
            },
            EntityChange::Deleted(entity) => (&**entity, true),
        };
        let paths = self.projectile_paths.entry(entity.class_id).or_insert_with(|| {
            let kind = match state.classes.get(entity.class_id)?.name.as_str() {
                "CFlashbangProjectile" => Grenade::Flash,
                "CSmokeGrenadeProjectile" => Grenade::Smoke,
                "CHEGrenadeProjectile" => Grenade::He,
                "CMolotovProjectile" => Grenade::Fire,
                "CDecoyProjectile" => Grenade::Decoy,
                _ => return None,
            };
            Some((kind, ProjectilePaths::new(state, entity.class_id)?))
        });
        let Some((kind, p)) = paths else { return };
        let kind = *kind;
        let pos = position(entity, [&p.cell_x, &p.cell_y, &p.cell_z], [&p.x, &p.y, &p.z]);
        let thrower = int(entity, &p.thrower);

        if deleted {
            // Fire has no detonate event with the right entity. The projectile
            // is removed when it bursts, so that is the place.
            if kind == Grenade::Fire {
                self.grenade_effect(entity.index, state.tick, pos);
            }
            return;
        }
        let Some(round) = self.round().filter(|_| !self.rules.warmup) else { return };
        let player = thrower
            .and_then(|h| state.entities.by_handle(h))
            .and_then(|pawn| self.pawn_owner(pawn.index));
        if let (Some(player), Some(throw_pos)) = (player, pos) {
            self.out.grenades.push(Thrown {
                kind,
                player,
                round,
                throw_tick: state.tick,
                throw_pos,
                effect_tick: None,
                effect_pos: None,
                entity: entity.index,
            });
        }
    }

    fn event(&mut self, state: &DemoState, event: &GameEvent) {
        let Some(round) = self.round().filter(|_| !self.rules.warmup) else { return };
        let tick = state.tick;
        match event.name() {
            "player_death" => {
                let Some(victim) = self.event_player(state, event, "userid") else { return };
                let attacker = self.event_player(state, event, "attacker");
                let assister = self.event_player(state, event, "assister");
                self.out.kills.push(Kill {
                    tick,
                    round,
                    attacker,
                    victim,
                    assister,
                    flash_assist: event.flag("assistedflash"),
                    weapon: event.str("weapon").unwrap_or("").to_string(),
                    headshot: event.flag("headshot"),
                    wallbang: event.flag("penetrated"),
                    through_smoke: event.flag("thrusmoke"),
                    attacker_blind: event.flag("attackerblind"),
                    friendly: self.is_friendly(round, attacker, victim),
                });
            }
            "player_hurt" => {
                let Some(victim) = self.event_player(state, event, "userid") else { return };
                let attacker = self.event_player(state, event, "attacker");
                let raw = event.int("dmg_health").unwrap_or(0) as i32;
                self.out.damage.push(Damage {
                    tick,
                    round,
                    attacker,
                    victim,
                    weapon: self.hurt_weapon(event.str("weapon").unwrap_or(""), attacker),
                    // For now the health that is left. `health_lost` changes it.
                    health: event.int("health").unwrap_or(0) as i32,
                    raw,
                    hitgroup: event.int("hitgroup").unwrap_or(0) as i32,
                    friendly: self.is_friendly(round, attacker, victim),
                });
            }
            "player_blind" => {
                let Some(victim) = self.event_player(state, event, "userid") else { return };
                let attacker = self.event_player(state, event, "attacker");
                let seconds = event.float("blind_duration").unwrap_or(0.0);
                let until = tick as f32 + seconds / state.tick_interval;
                self.blind_until[victim] = self.blind_until[victim].max(until);
                self.out.blinds.push(Blind {
                    tick,
                    round,
                    attacker,
                    victim,
                    seconds,
                    friendly: self.is_friendly(round, attacker, victim),
                });
            }
            "smokegrenade_detonate"
            | "flashbang_detonate"
            | "hegrenade_detonate"
            | "decoy_started" => {
                let xyz = ["x", "y", "z"].map(|k| event.float(k).unwrap_or(0.0));
                if let Some(entity) = event.int("entityid") {
                    self.grenade_effect(entity as usize, tick, Some(xyz));
                }
            }
            "bomb_planted" => {
                let player = self.event_player(state, event, "userid");
                self.out.rounds[round].plant = Some(Plant { tick, player });
            }
            "buytime_ended" => self.buy_time = false,
            _ => {}
        }
    }

    fn packet_end(&mut self, state: &DemoState) {
        if state.tick < 0 {
            return;
        }
        self.out.last_tick = state.tick;
        self.find_classes(state);
        self.update_round(state);
        self.pawns.clear();
        for slot in 0..SLOTS {
            self.update_player(state, slot);
        }
    }
}

impl Collector {
    fn grenade_effect(&mut self, entity: usize, tick: i32, pos: Option<Vec3>) {
        // Entity indexes are used again, so take the latest one.
        let thrown = self.out.grenades.iter_mut().rev().find(|g| g.entity == entity);
        if let Some(g) = thrown.filter(|g| g.effect_tick.is_none()) {
            g.effect_tick = Some(tick);
            g.effect_pos = pos;
        }
    }

    fn finish(mut self, state: &DemoState) -> Match {
        self.out.map = state.header.map_name().to_string();
        self.out.build = state.header.patch_version();
        self.out.tick_rate = 1.0 / state.tick_interval;
        if let Some(last) = self.out.rounds.last_mut() {
            last.last_tick = self.out.last_tick;
        }
        let players = self.out.players.len();
        for round in &mut self.out.rounds {
            round.players.resize(players, None);
        }
        health_lost(&mut self.out);
        self.out
    }
}

/// Replaces the health that is left after a hit with the health that it took.
///
/// The damage in the event is no good for this: it is not capped (a headshot on
/// someone with 5 health can say 127) and it is rounded down.
fn health_lost(m: &mut Match) {
    let mut damage = std::mem::take(&mut m.damage);
    // Tick of the last hit and health after it, for several hits in one tick.
    let mut last: HashMap<PlayerId, (i32, i32)> = HashMap::new();
    for hit in &mut damage {
        let before = match last.get(&hit.victim) {
            Some(&(tick, health)) if tick == hit.tick => health,
            _ => m.before(hit.victim, hit.tick).map_or(100, |t| t.health.into()),
        };
        // A damaged file can say anything here, and the sums must not overflow.
        let after = hit.health.clamp(0, u8::MAX.into());
        hit.health = (before - after).max(0);
        last.insert(hit.victim, (hit.tick, after));
    }
    m.damage = damage;
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::Builder;
    use Side::{Ct, T};

    #[test]
    fn replayed_rounds_replace_the_old_ones() {
        let mut c = Collector::default();
        for (number, tick) in [(1, 100), (2, 200), (3, 300)] {
            c.start_round(number, tick);
            c.out.blinds.push(Blind {
                tick,
                round: c.out.rounds.len() - 1,
                attacker: None,
                victim: 0,
                seconds: 1.0,
                friendly: false,
            });
        }
        // The server goes back to the start of round 2.
        c.start_round(2, 400);
        let rounds: Vec<_> = c.out.rounds.iter().map(|r| (r.number, r.start_tick)).collect();
        assert_eq!(rounds, [(1, 100), (2, 400)]);
        assert_eq!(c.out.rounds[0].last_tick, 399);
        assert_eq!(c.out.blinds.len(), 1);
    }

    #[test]
    fn impossible_health_after_a_hit() {
        let mut b = Builder::new(&[T, T, Ct, Ct]);
        b.round(T).damage(5.0, 0, 2, 40, "ak47").damage(6.0, 0, 3, 40, "ak47");
        let mut m = b.build();
        // `health` is what is left here, until `health_lost` has run.
        m.damage[0].health = i32::MIN;
        m.damage[1].health = i32::MAX;
        health_lost(&mut m);
        assert_eq!([m.damage[0].health, m.damage[1].health], [100, 0]);
    }

    #[test]
    fn records_give_velocity_but_not_for_teleports() {
        let mut c = Collector::default();
        c.out.ticks.push(Vec::new());
        let row = |tick, x| PlayerTick { tick, pos: [x, 0.0, 0.0], ..Default::default() };
        for r in [row(1, 0.0), row(2, 4.0), row(3, 5000.0), row(3, 6.0)] {
            c.push_row(0, r, 1.0 / 64.0);
        }
        let speeds: Vec<_> = c.out.ticks[0].iter().map(|t| (t.tick, t.vel[0])).collect();
        // The second record for tick 3 replaces the first.
        assert_eq!(speeds, [(1, 0.0), (2, 256.0), (3, 128.0)]);
    }
}
