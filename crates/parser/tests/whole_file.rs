//! Parses a made-up demo from the first byte to the last.

#![allow(clippy::panic)]

use demo_parser::proto::{CsvcMsgServerInfo, SvcMessages};
use demo_parser::{
    DemoParser, DemoState, DemoStream, EntityChange, FieldPath, GameEvent, ParseError, Value,
    Visitor,
};
use prost::Message;
use test_demo::writer::*;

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

/// Found by the fuzz test: a tick near the largest number made sums overflow.
#[test]
fn impossible_ticks_are_errors() {
    for (tick, fine) in [(5, true), (-1, true), (-2, false), (i32::MAX, false)] {
        let mut file = DemoWriter::default();
        file.packet(tick, &[]);
        let data = file.finish();
        let result = DemoParser::new(&data).and_then(|mut p| p.run(&mut Log::default()));
        assert_eq!(result.is_ok(), fine, "{tick}");
    }
}

/// Also found by the fuzz test: a tiny tick interval made 5 seconds overflow.
#[test]
fn impossible_tick_rates_are_errors() {
    let id = SvcMessages::SvcServerInfo as i32;
    for (interval, fine) in [(1.0 / 64.0, true), (1e-30, false), (0.0, false), (f32::NAN, false)] {
        let info = CsvcMsgServerInfo { tick_interval: Some(interval), ..Default::default() };
        let mut file = DemoWriter::default();
        file.packet(0, &[(id, info.encode_to_vec())]);
        let data = file.finish();
        let result = DemoParser::new(&data).and_then(|mut p| p.run(&mut Log::default()));
        assert_eq!(result.is_ok(), fine, "{interval}");
    }
}

/// Every entity asks for element 16383 of a list, which is only a few bytes in the
/// file but 16384 values in memory.
#[test]
fn small_files_can_not_use_up_the_memory() -> demo_parser::Result<()> {
    let list = [field("m_list", "CNetworkUtlVectorBase< uint32 >")];
    let tables = send_tables(&[("CBomb", &list)]);
    let path = |i| FieldPath::new(&[0, i]).into_iter();
    let bomb = |entities: usize| {
        let updates: Vec<EntityUpdate> = (0..entities)
            .map(|i| {
                let fields = path(16383).map(|p| (p, Val::Unsigned(1))).collect();
                (i, Change::Create { class: 0, serial: 1 }, fields)
            })
            .collect();
        let info = CsvcMsgServerInfo { max_classes: Some(1), ..Default::default() };
        let mut file = DemoWriter::default();
        file.send_tables(&tables);
        file.class_info(&["CBomb"]);
        let messages = [
            (SvcMessages::SvcServerInfo as i32, info.encode_to_vec()),
            (SvcMessages::SvcPacketEntities as i32, packet_entities(&updates, 1).encode_to_vec()),
        ];
        file.packet(0, &messages);
        file.finish()
    };
    let run = |data: &[u8]| DemoParser::new(data)?.run(&mut Log::default());

    run(&bomb(10))?;
    let data = bomb(10_000);
    assert!(data.len() < 200_000, "{}", data.len());
    let Err(ParseError::AtTick { source, .. }) = run(&data) else { panic!("no error") };
    assert!(matches!(*source, ParseError::TooLarge(..)), "{source}");
    Ok(())
}

/// The browser gets the file in pieces. Where they are cut must not matter.
#[test]
fn pieces_of_any_size_give_the_same() -> Result<(), ParseError> {
    let data = test_demo::match_file();
    let mut whole = Log::default();
    DemoParser::new(&data)?.run(&mut whole)?;
    for size in [1, 7, 16, 17, 4096, data.len()] {
        let (mut stream, mut log) = (DemoStream::default(), Log::default());
        for piece in data.chunks(size) {
            stream.push(piece, &mut log)?;
        }
        stream.finish()?;
        assert_eq!(
            (log.packets, log.created, log.deleted),
            (whole.packets, whole.created, whole.deleted)
        );
        assert_eq!(log.events, whole.events);
        assert_eq!(stream.state().packets, whole.packets);
    }
    Ok(())
}

#[test]
fn a_stream_that_ends_too_early() {
    let data = test_demo::match_file();
    let end = |bytes: &[u8]| {
        let mut stream = DemoStream::default();
        stream.push(bytes, &mut Log::default()).and_then(|()| stream.finish())
    };
    assert!(end(&data).is_ok());
    assert!(matches!(end(&data[..data.len() / 2]), Err(ParseError::AtTick { .. })));
    assert!(matches!(end(b""), Err(ParseError::BadMagic)));
    assert!(matches!(end(&data[..12]), Err(ParseError::UnexpectedEof(_))));
    assert!(matches!(end(b"not a demo, but long enough"), Err(ParseError::BadMagic)));
}
