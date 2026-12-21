//! Commands that print what the parser sees, without any game logic. The oracle
//! comparison uses them too.

use crate::AnyResult;
use demo_parser::entity::handle_index;
use demo_parser::{DemoParser, DemoState, EventValue, FieldPath, GameEvent, Value, Visitor};
use serde_json::{json, Map, Value as Json};
use std::collections::HashMap;
use std::io::{BufWriter, Write};
use std::path::Path;

const CONTROLLER: &str = "CCSPlayerController";
const PAWN: &str = "CCSPlayerPawn";

/// Steam IDs are strings in JSON, because JavaScript rounds large numbers.
fn steam_id(state: &DemoState, slot: usize) -> Json {
    match state.players.get(&slot) {
        Some(p) => Json::String(p.xuid().to_string()),
        None => Json::Null,
    }
}

struct Nothing;
impl Visitor for Nothing {}

pub fn info(demo: &Path) -> AnyResult {
    let data = std::fs::read(demo)?;
    let mut parser = DemoParser::new(&data)?;
    parser.run(&mut Nothing)?;
    let state = parser.state();
    let players: Vec<Json> = state
        .players
        .iter()
        .map(|(slot, p)| {
            json!({
                "slot": slot,
                "steam_id": p.xuid().to_string(),
                "name": String::from_utf8_lossy(p.name()),
                "is_gotv": p.ishltv(),
                "is_bot": p.fakeplayer(),
            })
        })
        .collect();
    let info = json!({
        "map": state.header.map_name(),
        "build": state.header.patch_version(),
        "server": state.header.server_name(),
        "last_tick": state.tick,
        "packets": state.packets,
        "tick_rate": (1.0 / state.tick_interval).round(),
        "players": players,
    });
    println!("{}", serde_json::to_string_pretty(&info)?);
    Ok(())
}

struct EventPrinter<'n, W: Write> {
    names: &'n [String],
    out: W,
    error: Option<std::io::Error>,
}

impl<W: Write> Visitor for EventPrinter<'_, W> {
    fn event(&mut self, state: &DemoState, event: &GameEvent) {
        if !self.names.is_empty() && !self.names.iter().any(|n| n == event.name()) {
            return;
        }
        let mut values = Map::new();
        for (key, value) in event.kind.keys.iter().zip(&event.values) {
            let value = match value {
                EventValue::Str(v) => json!(v),
                EventValue::Float(v) => json!(v),
                EventValue::Int(v) => json!(v),
                EventValue::U64(v) => json!(v.to_string()),
                EventValue::Bool(v) => json!(v),
                EventValue::Player(_) => {
                    let id = event.player(key).map_or(Json::Null, |slot| steam_id(state, slot));
                    values.insert(format!("{key}_steam_id"), id);
                    json!(event.player(key))
                }
            };
            values.insert(key.clone(), value);
        }
        let line = json!({ "tick": event.tick, "event": event.name(), "values": values });
        if let Err(e) = writeln!(self.out, "{line}") {
            self.error.get_or_insert(e);
        }
    }
}

pub fn events(demo: &Path, names: &[String]) -> AnyResult {
    let data = std::fs::read(demo)?;
    let out = BufWriter::new(std::io::stdout().lock());
    let mut printer = EventPrinter { names, out, error: None };
    let mut parser = DemoParser::new(&data)?;
    // Step by step, to stop early if the output is closed.
    while parser.step(&mut printer)? {
        if let Some(e) = printer.error.take() {
            return Err(e.into());
        }
    }
    printer.out.flush()?;
    Ok(())
}

struct PropPrinter<'n, W: Write> {
    every: i32,
    fields: &'n [String],
    /// Class id to the path of each wanted field. Looked up once per class.
    paths: HashMap<usize, Vec<Option<FieldPath>>>,
    pawn_handle: Option<FieldPath>,
    last_tick: i32,
    out: W,
    error: Option<std::io::Error>,
}

fn to_json(value: &Value) -> Json {
    match value {
        Value::Bool(v) => json!(v),
        Value::I64(v) => json!(v),
        Value::U64(v) => json!(v),
        Value::F32(v) => json!(v),
        Value::Vec2(v) => json!(v),
        Value::Vec3(v) => json!(v),
        Value::Floats(v) => json!(&v[..]),
        Value::Bytes(v) => json!(&v[..]),
        Value::Str(v) => json!(&**v),
        Value::Table(_) => json!(true),
    }
}

impl<W: Write> PropPrinter<'_, W> {
    fn line(&mut self, state: &DemoState, slot: usize) -> Option<Json> {
        let controller = state.entities.get(slot + 1)?;
        if state.classes.get(controller.class_id)?.name != CONTROLLER {
            return None;
        }
        if self.pawn_handle.is_none() {
            let serializer = state.classes[controller.class_id].serializer;
            self.pawn_handle = state.schema.path(serializer, "m_hPlayerPawn");
        }
        let handle = controller.get(&self.pawn_handle?)?.as_u64()?;
        let pawn = handle_index(handle).and_then(|_| state.entities.by_handle(handle));

        let mut values = Map::new();
        for (class_name, entity) in [(CONTROLLER, Some(controller)), (PAWN, pawn)] {
            let Some(entity) = entity else { continue };
            let class = &state.classes[entity.class_id];
            let paths = self.paths.entry(entity.class_id).or_insert_with(|| {
                let own =
                    |f: &String| f.strip_prefix(class_name)?.strip_prefix('.').map(str::to_owned);
                self.fields.iter().map(|f| state.schema.path(class.serializer, &own(f)?)).collect()
            });
            for (field, path) in self.fields.iter().zip(paths) {
                if let Some(value) = path.as_ref().and_then(|p| entity.get(p)) {
                    values.insert(field.clone(), to_json(value));
                }
            }
        }
        Some(json!({ "tick": state.tick, "steam_id": steam_id(state, slot), "values": values }))
    }
}

impl<W: Write> Visitor for PropPrinter<'_, W> {
    fn packet_end(&mut self, state: &DemoState) {
        if state.tick < 0 || state.tick % self.every != 0 || state.tick == self.last_tick {
            return;
        }
        self.last_tick = state.tick;
        for slot in 0..64 {
            if let Some(line) = self.line(state, slot) {
                if let Err(e) = writeln!(self.out, "{line}") {
                    self.error.get_or_insert(e);
                }
            }
        }
    }
}

pub fn props(demo: &Path, every: i32, fields: &[String]) -> AnyResult {
    let data = std::fs::read(demo)?;
    let mut printer = PropPrinter {
        every: every.max(1),
        fields,
        paths: HashMap::new(),
        pawn_handle: None,
        last_tick: -1,
        out: BufWriter::new(std::io::stdout().lock()),
        error: None,
    };
    let mut parser = DemoParser::new(&data)?;
    while parser.step(&mut printer)? {
        if let Some(e) = printer.error.take() {
            return Err(e.into());
        }
    }
    printer.out.flush()?;
    // A field that no class has is most likely a typo.
    for (i, field) in fields.iter().enumerate() {
        if printer.paths.values().all(|p| p[i].is_none()) {
            return Err(format!("no player entity has a field {field}").into());
        }
    }
    Ok(())
}
