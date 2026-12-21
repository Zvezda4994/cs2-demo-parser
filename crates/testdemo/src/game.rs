//! A small match, tick by tick.

use crate::writer::*;
use demo_parser::proto::*;
use demo_parser::schema::Schema;
use prost::Message;
use std::collections::BTreeMap;

/// Name, Steam ID and team (2 is T, 3 is CT).
pub const PLAYERS: [(&str, u64, u64); 4] =
    [("Alpha", 1001, 2), ("Bravo", 1002, 2), ("Charlie", 1003, 3), ("Delta", 1004, 3)];

const BODY: [Field; 6] = [
    field("m_cellX", "uint16"),
    field("m_cellY", "uint16"),
    field("m_cellZ", "uint16"),
    field("m_vecX", "CNetworkedQuantizedFloat"),
    field("m_vecY", "CNetworkedQuantizedFloat"),
    field("m_vecZ", "CNetworkedQuantizedFloat"),
];
const CONTROLLER: [Field; 3] = [
    field("m_iTeamNum", "uint8"),
    field("m_hPlayerPawn", "CHandle< CCSPlayerPawn >"),
    table("m_pInGameMoneyServices", "MoneyServices*", "MoneyServices"),
];
const MONEY: [Field; 2] = [field("m_iAccount", "int32"), field("m_iCashSpentThisRound", "int32")];
const PAWN: [Field; 18] = [
    table("CBodyComponent", "CBodyComponent", "Body"),
    field("m_lifeState", "uint8"),
    field("m_iHealth", "int32"),
    field("m_ArmorValue", "int32"),
    field("m_angEyeAngles", "QAngle"),
    field("m_fFlags", "uint32"),
    field("m_bIsWalking", "bool"),
    field("m_bIsScoped", "bool"),
    field("m_bIsDefusing", "bool"),
    field("m_szLastPlaceName", "char[18]"),
    field("m_unCurrentEquipmentValue", "uint16"),
    field("m_unFreezetimeEndEquipmentValue", "uint16"),
    field("m_bSpottedByMask", "uint32[2]"),
    field("m_iTeamNum", "uint8"),
    table("m_pItemServices", "ItemServices*", "ItemServices"),
    table("m_pMovementServices", "MovementServices*", "MovementServices"),
    table("m_pWeaponServices", "WeaponServices*", "WeaponServices"),
    field("m_nUnused", "uint64"),
];
const ITEMS: [Field; 2] = [field("m_bHasHelmet", "bool"), field("m_bHasDefuser", "bool")];
const MOVEMENT: [Field; 1] = [field("m_flDuckAmount", "float32")];
const WEAPONS: [Field; 3] = [
    field("m_hActiveWeapon", "CHandle< CBasePlayerWeapon >"),
    field("m_hMyWeapons", "CNetworkUtlVectorBase< CHandle< CBasePlayerWeapon > >"),
    field("m_iAmmo", "uint16[32]"),
];
const WEAPON: [Field; 2] = [
    field("m_iItemDefinitionIndex", "uint16"),
    Field { name: "m_iClip1", type_name: "int32", writer: "minusone", inside: "" },
];
const PROXY: [Field; 1] = [table("m_pGameRules", "CCSGameRules*", "CCSGameRules")];
const RULES: [Field; 5] = [
    field("m_bWarmupPeriod", "bool"),
    field("m_bFreezePeriod", "bool"),
    field("m_totalRoundsPlayed", "int32"),
    field("m_iRoundWinStatus", "int32"),
    field("m_eRoundWinReason", "int32"),
];
const PROJECTILE: [Field; 2] = [
    table("CBodyComponent", "CBodyComponent", "Body"),
    field("m_hThrower", "CHandle< CBaseEntity >"),
];

const SERIALIZERS: [(&str, &[Field]); 12] = [
    ("CCSPlayerController", &CONTROLLER),
    ("CCSPlayerPawn", &PAWN),
    ("CCSGameRulesProxy", &PROXY),
    ("CWeaponTest", &WEAPON),
    ("CFlashbangProjectile", &PROJECTILE),
    ("Body", &BODY),
    ("MoneyServices", &MONEY),
    ("ItemServices", &ITEMS),
    ("MovementServices", &MOVEMENT),
    ("WeaponServices", &WEAPONS),
    ("CCSGameRules", &RULES),
    ("CUnused", &[]),
];
/// The first serializers are also the entity classes, with the same number.
const CLASSES: usize = 5;
const CLASS_ID_BITS: u32 = 3;
const CONTROLLER_CLASS: usize = 0;
const PAWN_CLASS: usize = 1;
const RULES_CLASS: usize = 2;
const WEAPON_CLASS: usize = 3;
const FLASH_CLASS: usize = 4;

const FIRST_PAWN: usize = 10;
const FIRST_WEAPON: usize = 20;
const RULES_ENTITY: usize = 30;
const FLASH_ENTITY: usize = 40;
const SERIAL: u32 = 5;

const AK47: u64 = 7;
const M4A1: u64 = 16;

const EVENTS: [(&str, &[(&str, i32)]); 4] = [
    (
        "player_death",
        &[("userid", 9), ("attacker", 9), ("assister", 9), ("weapon", 1), ("headshot", 6)],
    ),
    (
        "player_hurt",
        &[
            ("userid", 9),
            ("attacker", 9),
            ("health", 5),
            ("dmg_health", 4),
            ("weapon", 1),
            ("hitgroup", 5),
        ],
    ),
    ("player_blind", &[("userid", 9), ("attacker", 9), ("blind_duration", 2)]),
    ("flashbang_detonate", &[("userid", 9), ("entityid", 8), ("x", 2), ("y", 2), ("z", 2)]),
];

#[derive(Clone, Copy)]
enum Key {
    Int(i32),
    Float(f32),
    Str(&'static str),
}

const NOBODY: i32 = -1;

struct Game {
    file: DemoWriter,
    schema: Schema,
    tick: i32,
    updates: BTreeMap<usize, EntityUpdate>,
    /// Class of every living entity.
    classes: BTreeMap<usize, usize>,
    messages: Vec<(i32, Vec<u8>)>,
}

fn handle(index: usize) -> u64 {
    index as u64 | u64::from(SERIAL) << 14
}

impl Game {
    fn new() -> Self {
        let tables = send_tables(&SERIALIZERS);
        // An empty schema would show up in every test, so no error handling here.
        let schema = schema(&tables).unwrap_or_default();
        let mut file = DemoWriter::default();
        let header = CDemoFileHeader {
            demo_file_stamp: "PBDEMS2\0".into(),
            map_name: Some("de_test".into()),
            ..Default::default()
        };
        file.frame(EDemoCommands::DemFileHeader, -1, &header.encode_to_vec());
        file.send_tables(&tables);
        file.class_info(&SERIALIZERS.map(|(name, _)| name)[..CLASSES]);
        let mut game = Game {
            file,
            schema,
            tick: -1,
            updates: BTreeMap::new(),
            classes: BTreeMap::new(),
            messages: Vec::new(),
        };
        game.signon();
        game
    }

    fn message(&mut self, id: i32, message: &impl Message) {
        self.messages.push((id, message.encode_to_vec()));
    }

    fn signon(&mut self) {
        let info = CsvcMsgServerInfo {
            max_classes: Some(CLASSES as i32),
            tick_interval: Some(1.0 / 64.0),
            ..Default::default()
        };
        self.message(SvcMessages::SvcServerInfo as i32, &info);

        // The parts of a player that are always there come from the baseline.
        let present = ["CBodyComponent", "m_pItemServices", "m_pMovementServices"];
        let mut fields: Vec<(&str, Val)> = present.map(|name| (name, Val::Present)).to_vec();
        fields.push(("m_pWeaponServices", Val::Present));
        fields.push(("m_lifeState", Val::Unsigned(0)));
        fields.push(("m_fFlags", Val::Unsigned(1)));
        let fields: Vec<_> = fields
            .into_iter()
            .filter_map(|(name, value)| Some((self.schema.path(PAWN_CLASS, name)?, value)))
            .collect();
        let mut baseline = crate::bits::BitWriter::default();
        write_fields(&mut baseline, &fields);
        let table =
            create_string_table("instancebaseline", &[(PAWN_CLASS.to_string(), baseline.finish())]);
        self.message(SvcMessages::SvcCreateStringTable as i32, &table);

        let users: Vec<_> = PLAYERS
            .iter()
            .enumerate()
            .map(|(slot, (name, id, _))| {
                let info = CMsgPlayerInfo {
                    name: Some(name.as_bytes().to_vec()),
                    xuid: Some(*id),
                    userid: Some(slot as i32),
                    ..Default::default()
                };
                (slot.to_string(), info.encode_to_vec())
            })
            .collect();
        let table = create_string_table("userinfo", &users);
        self.message(SvcMessages::SvcCreateStringTable as i32, &table);

        let descriptors = EVENTS.iter().enumerate().map(|(id, (name, keys))| {
            c_msg_source1_legacy_game_event_list::DescriptorT {
                eventid: Some(id as i32),
                name: Some(name.to_string()),
                keys: keys
                    .iter()
                    .map(|(name, kind)| c_msg_source1_legacy_game_event_list::KeyT {
                        name: Some(name.to_string()),
                        r#type: Some(*kind),
                    })
                    .collect(),
            }
        });
        let list = CMsgSource1LegacyGameEventList { descriptors: descriptors.collect() };
        self.message(EBaseGameEvents::GeSource1LegacyGameEventList as i32, &list);
        self.packet();
    }

    fn create(&mut self, index: usize, class: usize) {
        self.classes.insert(index, class);
        let change = Change::Create { class, serial: SERIAL };
        self.updates.insert(index, (index, change, Vec::new()));
    }

    fn delete(&mut self, index: usize) {
        self.classes.remove(&index);
        self.updates.insert(index, (index, Change::Delete, Vec::new()));
    }

    fn set(&mut self, index: usize, name: &str, value: Val) {
        let class = self.classes.get(&index).copied().unwrap_or(usize::MAX);
        let path = self.schema.path(class, name);
        debug_assert!(path.is_some(), "{name}");
        let Some(path) = path else { return };
        let update = self.updates.entry(index).or_insert((index, Change::Update, Vec::new()));
        match update.2.iter_mut().find(|(p, _)| *p == path) {
            Some(old) => old.1 = value,
            None => update.2.push((path, value)),
        }
    }

    fn set_pos(&mut self, index: usize, pos: [f32; 3]) {
        for (axis, v) in ["X", "Y", "Z"].iter().zip(pos) {
            let cell = ((v + 16384.0) / 512.0).floor();
            let offset = v + 16384.0 - cell * 512.0;
            self.set(index, &format!("CBodyComponent.m_cell{axis}"), Val::Unsigned(cell as u64));
            self.set(index, &format!("CBodyComponent.m_vec{axis}"), Val::Float(offset));
        }
    }

    fn event(&mut self, name: &str, keys: &[Key]) {
        let Some(id) = EVENTS.iter().position(|(n, _)| *n == name) else { return };
        let keys = keys.iter().zip(EVENTS[id].1).map(|(key, (_, kind))| {
            let mut out = csvc_msg_game_event::KeyT { r#type: Some(*kind), ..Default::default() };
            match (*key, kind) {
                (Key::Int(v), 4 | 9) => out.val_short = Some(v),
                (Key::Int(v), 5) => out.val_byte = Some(v),
                (Key::Int(v), 6) => out.val_bool = Some(v != 0),
                (Key::Int(v), _) => out.val_long = Some(v),
                (Key::Float(v), _) => out.val_float = Some(v),
                (Key::Str(v), _) => out.val_string = Some(v.as_bytes().to_vec()),
            }
            out
        });
        let msg = CsvcMsgGameEvent {
            eventid: Some(id as i32),
            keys: keys.collect(),
            ..Default::default()
        };
        self.message(EBaseGameEvents::GeSource1LegacyGameEvent as i32, &msg);
    }

    /// Writes everything that happened in this tick and goes to the next one.
    fn packet(&mut self) {
        let updates: Vec<_> = std::mem::take(&mut self.updates).into_values().collect();
        if !updates.is_empty() {
            let msg = packet_entities(&updates, CLASS_ID_BITS);
            self.message(SvcMessages::SvcPacketEntities as i32, &msg);
        }
        let messages = std::mem::take(&mut self.messages);
        self.file.packet(self.tick, &messages);
        self.tick += 1;
    }

    fn run_until(&mut self, tick: i32) {
        while self.tick < tick {
            self.packet();
        }
    }

    fn rules(&mut self, name: &str, value: Val) {
        self.set(RULES_ENTITY, &format!("m_pGameRules.{name}"), value);
    }

    fn spawn_players(&mut self) {
        for (i, (_, _, team)) in PLAYERS.iter().enumerate() {
            let (controller, pawn, weapon) = (i + 1, FIRST_PAWN + i, FIRST_WEAPON + i);
            self.create(controller, CONTROLLER_CLASS);
            self.set(controller, "m_iTeamNum", Val::Unsigned(*team));
            self.set(controller, "m_hPlayerPawn", Val::Unsigned(handle(pawn)));
            self.set(controller, "m_pInGameMoneyServices", Val::Present);

            self.create(pawn, PAWN_CLASS);
            self.set(pawn, "m_pWeaponServices.m_hActiveWeapon", Val::Unsigned(handle(weapon)));
            self.set(pawn, "m_pWeaponServices.m_hMyWeapons", Val::Unsigned(1));
            self.set(pawn, "m_pWeaponServices.m_hMyWeapons.0", Val::Unsigned(handle(weapon)));
            self.set(pawn, "m_szLastPlaceName", Val::Str("Spawn"));

            self.create(weapon, WEAPON_CLASS);
            let id = if *team == 2 { AK47 } else { M4A1 };
            self.set(weapon, "m_iItemDefinitionIndex", Val::Unsigned(id));
            self.set(weapon, "m_iClip1", Val::MinusOne(30));
        }
        self.create(RULES_ENTITY, RULES_CLASS);
        self.set(RULES_ENTITY, "m_pGameRules", Val::Present);
        self.rules("m_bWarmupPeriod", Val::Bool(true));
    }

    /// Everybody has 4000, spends 3700 and starts at the given places.
    fn start_round(&mut self, played: i64, places: [[f32; 3]; 4]) {
        self.rules("m_bWarmupPeriod", Val::Bool(false));
        self.rules("m_bFreezePeriod", Val::Bool(true));
        self.rules("m_totalRoundsPlayed", Val::Signed(played));
        self.rules("m_iRoundWinStatus", Val::Signed(0));
        for (i, place) in places.into_iter().enumerate() {
            let pawn = FIRST_PAWN + i;
            self.set_pos(pawn, place);
            self.set(pawn, "m_iHealth", Val::Signed(100));
            self.set(pawn, "m_lifeState", Val::Unsigned(0));
            self.set(pawn, "m_ArmorValue", Val::Signed(100));
            self.set(pawn, "m_pItemServices.m_bHasHelmet", Val::Bool(true));
            self.set(pawn, "m_unFreezetimeEndEquipmentValue", Val::Unsigned(3700));
            self.set(pawn, "m_unCurrentEquipmentValue", Val::Unsigned(3700));
            self.set(pawn, "m_angEyeAngles", Val::Vec3([0.0, 90.0, 0.0]));
            let money = "m_pInGameMoneyServices";
            self.set(i + 1, &format!("{money}.m_iAccount"), Val::Signed(300));
            self.set(i + 1, &format!("{money}.m_iCashSpentThisRound"), Val::Signed(3700));
        }
    }

    fn end_round(&mut self, winner: i64, reason: i64) {
        self.rules("m_iRoundWinStatus", Val::Signed(winner));
        self.rules("m_eRoundWinReason", Val::Signed(reason));
    }

    fn shoot(&mut self, player: usize, weapon: u64, moving: f32) {
        let extra =
            c_msg_te_fire_bullets::Extra { inaccuracy_move: Some(moving), ..Default::default() };
        let msg = CMsgTeFireBullets {
            player: Some(handle(FIRST_PAWN + player) as u32),
            item_def_index: Some(weapon as u32),
            inaccuracy: Some(0.05),
            angles: Some(CMsgQAngle { x: Some(0.0), y: Some(90.0), z: None }),
            extra: Some(extra),
            ..Default::default()
        };
        self.message(ECsgoGameEvents::GeFireBulletsId as i32, &msg);
    }

    fn kill(&mut self, attacker: usize, victim: usize, weapon: &'static str, headshot: bool) {
        let pawn = FIRST_PAWN + victim;
        self.set(pawn, "m_iHealth", Val::Signed(0));
        self.set(pawn, "m_lifeState", Val::Unsigned(2));
        let (a, v) = (Key::Int(attacker as i32), Key::Int(victim as i32));
        let hit = Key::Int(if headshot { 1 } else { 2 });
        // The raw damage is more than anyone has, as with a real headshot.
        self.event("player_hurt", &[v, a, Key::Int(0), Key::Int(140), Key::Str(weapon), hit]);
        self.event(
            "player_death",
            &[v, a, Key::Int(NOBODY), Key::Str(weapon), Key::Int(headshot.into())],
        );
    }
}

/// The file of a match with two rounds, 64 ticks per second:
///
/// ```text
/// tick   64  round 1 starts, freeze time ends at 128
/// tick  128  Alpha walks with 128 units/s in x until tick 320
/// tick  200  Alpha throws a flash, it goes off at 260 and blinds Delta for 2 s
/// tick  320  Alpha kills Charlie with a headshot
/// tick  400  Delta kills Alpha
/// tick  500  Bravo kills Delta, which trades Alpha. T wins.
/// tick  700  round 2 starts, freeze time ends at 764
/// tick 2164  Delta kills Bravo, who has 3 grenades and is 1500 units from Alpha
/// tick 2264  Alpha shoots twice while moving and is killed by Charlie. CT wins.
/// tick 2399  the last packet
/// ```
pub fn match_file() -> Vec<u8> {
    let mut g = Game::new();
    g.spawn_players();
    g.run_until(64);

    g.start_round(0, [[0.0; 3], [0.0, 400.0, 0.0], [800.0, 0.0, 0.0], [800.0, 400.0, 0.0]]);
    g.run_until(128);
    g.rules("m_bFreezePeriod", Val::Bool(false));
    for step in 1..=192 {
        g.packet();
        g.set_pos(FIRST_PAWN, [step as f32 * 2.0, 0.0, 0.0]);
        if g.tick == 200 {
            g.create(FLASH_ENTITY, FLASH_CLASS);
            g.set(FLASH_ENTITY, "CBodyComponent", Val::Present);
            g.set_pos(FLASH_ENTITY, [150.0, 0.0, 60.0]);
            g.set(FLASH_ENTITY, "m_hThrower", Val::Unsigned(handle(FIRST_PAWN)));
        }
        if g.tick == 260 {
            let pos = [700.0, 300.0, 10.0].map(Key::Float);
            g.event(
                "flashbang_detonate",
                &[Key::Int(0), Key::Int(FLASH_ENTITY as i32), pos[0], pos[1], pos[2]],
            );
            g.event("player_blind", &[Key::Int(3), Key::Int(0), Key::Float(2.0)]);
            g.delete(FLASH_ENTITY);
        }
    }
    g.shoot(0, AK47, 0.0);
    g.kill(0, 2, "ak47", true);
    g.run_until(400);
    g.kill(3, 0, "m4a1", false);
    g.run_until(500);
    g.kill(1, 3, "ak47", false);
    g.end_round(2, 9);
    g.run_until(700);

    g.start_round(1, [[0.0; 3], [0.0, 1500.0, 0.0], [800.0, 0.0, 0.0], [800.0, 1500.0, 0.0]]);
    for (ammo, count) in [(14, 2), (15, 1)] {
        let name = format!("m_pWeaponServices.m_iAmmo.{ammo}");
        g.set(FIRST_PAWN + 1, &name, Val::Unsigned(count));
    }
    g.run_until(764);
    g.rules("m_bFreezePeriod", Val::Bool(false));
    g.run_until(2164);
    g.kill(3, 1, "m4a1", false);
    g.run_until(2264);
    g.shoot(0, AK47, 0.04);
    g.shoot(0, AK47, 0.045);
    g.kill(2, 0, "m4a1", false);
    g.end_round(3, 8);
    g.run_until(2400);
    g.file.finish()
}
