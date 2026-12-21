//! Parses a made-up demo from the first byte to the last.

use demo_parser::{DemoParser, DemoState, EntityChange, GameEvent, Value, Visitor};

#[derive(Default)]
struct Log {
    events: Vec<(i32, String)>,
    created: usize,
    deleted: usize,
    packets: usize,
}

impl Visitor for Log {
    fn event(&mut self, state: &DemoState, event: &GameEvent) {
        self.events.push((state.tick, event.name().to_string()));
    }

    fn entity(&mut self, _: &DemoState, change: &EntityChange) {
        match change {
            EntityChange::Created(_) => self.created += 1,
            EntityChange::Deleted(_) => self.deleted += 1,
            EntityChange::Updated(_) => {}
        }
    }

    fn packet_end(&mut self, _: &DemoState) {
        self.packets += 1;
    }
}

#[test]
fn whole_file() -> demo_parser::Result<()> {
    let data = test_demo::match_file();
    let mut log = Log::default();
    let mut parser = DemoParser::new(&data)?;
    parser.run(&mut log)?;

    let state = parser.state();
    assert_eq!(state.header.map_name(), "de_test");
    assert_eq!(state.players.len(), 4);
    assert_eq!((log.created, log.deleted), (14, 1));
    // Ticks -1 to 2399.
    assert_eq!((log.packets, state.packets), (2401, 2401));
    let deaths: Vec<i32> =
        log.events.iter().filter(|(_, name)| name == "player_death").map(|(t, _)| *t).collect();
    assert_eq!(deaths, [320, 400, 500, 2164, 2264]);

    // A field that came from the baseline, one that was set at the start, and
    // elements of arrays.
    let pawn = state.entities.get(11);
    let get = |name: &str| {
        let path = state.schema.path(state.schema.find("CCSPlayerPawn")?, name)?;
        pawn?.get(&path).cloned()
    };
    assert_eq!(get("m_fFlags"), Some(Value::U64(1)));
    assert_eq!(get("m_szLastPlaceName"), Some(Value::Str("Spawn".into())));
    assert_eq!(get("m_pWeaponServices.m_iAmmo.15"), Some(Value::U64(1)));
    assert_eq!(get("m_pWeaponServices.m_iAmmo.13"), None);
    assert_eq!(get("m_angEyeAngles"), Some(Value::Vec3([0.0, 90.0, 0.0])));
    Ok(())
}
