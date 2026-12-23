//! Ties everything together: reads frames in order and keeps the game state.

use crate::bits::BitReader;
use crate::entity::{Baselines, Class, DecodeContext, Entities, EntityChange};
use crate::error::{ParseError, Result};
use crate::event::{EventTypes, GameEvent};
use crate::frame::{parse_frame, parse_header, Frame, FrameReader, Parsed, HEADER_SIZE};
use crate::proto::*;
use crate::schema::Schema;
use crate::string_table::{StringTables, TableChange};
use prost::Message;
use std::collections::BTreeMap;

const BASELINE_TABLE: &str = "instancebaseline";
const USER_TABLE: &str = "userinfo";
/// Three days of play. Everything that uses ticks can add some seconds to one
/// without thinking about overflow.
const MAX_TICK: i32 = 1 << 24;

/// Receives what the parser finds. Every method has an empty default, so an
/// implementation only needs the ones it cares about.
///
/// Events and messages of a packet are held back until the entities of the same
/// packet are updated. So in `event`, positions and health are those at the end
/// of that tick.
#[allow(unused_variables)]
pub trait Visitor {
    fn event(&mut self, state: &DemoState, event: &GameEvent) {}

    /// Called for each net message with an id in `wanted_messages`.
    fn message(&mut self, state: &DemoState, id: i32, data: &[u8]) {}

    fn wanted_messages(&self) -> &[i32] {
        &[]
    }

    fn entity(&mut self, state: &DemoState, change: &EntityChange) {}

    /// Called after all changes of one packet, which is once per recorded tick.
    fn packet_end(&mut self, state: &DemoState) {}
}

/// The state of the game at the current point of the demo.
#[derive(Default)]
pub struct DemoState {
    pub tick: i32,
    pub header: CDemoFileHeader,
    pub schema: Schema,
    pub classes: Vec<Class>,
    pub tables: StringTables,
    pub entities: Entities,
    /// Player infos by slot. The controller entity has index slot + 1.
    pub players: BTreeMap<usize, CMsgPlayerInfo>,
    /// Seconds between two ticks. 1/64 in CS2.
    pub tick_interval: f32,
    /// How many packets of the match were decoded.
    pub packets: usize,
}

/// Decodes frames one after the other. It does not care where they come from.
struct Decoder {
    state: DemoState,
    class_id_bits: u32,
    baselines: Baselines,
    event_types: EventTypes,
    // Buffers that are used again for each packet.
    changes: Vec<EntityChange>,
    held_back: Vec<HeldBack>,
}

enum HeldBack {
    Event(GameEvent),
    Message(i32, Vec<u8>),
}

fn decode<M: Message + Default>(data: &[u8], what: &'static str) -> Result<M> {
    M::decode(data).map_err(|e| ParseError::Protobuf(what, e))
}

/// Parses a demo that is in memory.
pub struct DemoParser<'a> {
    frames: FrameReader<'a>,
    decoder: Decoder,
}

impl<'a> DemoParser<'a> {
    pub fn new(data: &'a [u8]) -> Result<Self> {
        Ok(DemoParser { frames: FrameReader::new(data)?, decoder: Decoder::new() })
    }

    pub fn state(&self) -> &DemoState {
        &self.decoder.state
    }

    /// Parses the whole demo. After an error the visitor still has everything
    /// from before it, so a demo that was cut off is not a total loss.
    pub fn run(&mut self, visitor: &mut impl Visitor) -> Result<()> {
        while self.step(visitor)? {}
        Ok(())
    }

    /// Parses one frame. Returns false at the end of the demo.
    pub fn step(&mut self, visitor: &mut impl Visitor) -> Result<bool> {
        let Some(frame) = self.frames.next() else { return Ok(false) };
        let frame = frame.map_err(|e| e.at_tick(self.decoder.state.tick))?;
        self.decoder.step(&frame, visitor)?;
        Ok(true)
    }
}

/// Parses a demo that arrives in pieces, for when the whole file should not be in
/// memory. It keeps only the bytes of a frame that is not complete yet.
///
/// ```
/// # struct Nothing;
/// # impl demo_parser::Visitor for Nothing {}
/// let file: &[u8] = &test_demo::match_file();
/// let mut stream = demo_parser::DemoStream::default();
/// for piece in file.chunks(1000) {
///     stream.push(piece, &mut Nothing)?;
/// }
/// stream.finish()?;
/// assert_eq!(stream.state().header.map_name(), "de_test");
/// # Ok::<(), demo_parser::ParseError>(())
/// ```
pub struct DemoStream {
    decoder: Decoder,
    waiting: Vec<u8>,
    /// Offset of `waiting` in the file.
    offset: usize,
    /// After `DEM_Stop` or an error nothing more is read.
    done: bool,
}

impl Default for DemoStream {
    fn default() -> Self {
        DemoStream { decoder: Decoder::new(), waiting: Vec::new(), offset: 0, done: false }
    }
}

impl DemoStream {
    pub fn state(&self) -> &DemoState {
        &self.decoder.state
    }

    /// Takes the next bytes of the file and parses every frame that is complete.
    pub fn push(&mut self, bytes: &[u8], visitor: &mut impl Visitor) -> Result<()> {
        if self.done {
            return Ok(());
        }
        self.waiting.extend_from_slice(bytes);
        let mut used = 0;
        if self.offset == 0 {
            if self.waiting.len() < HEADER_SIZE {
                return Ok(());
            }
            parse_header(&self.waiting).inspect_err(|_| self.done = true)?;
            used = HEADER_SIZE;
        }
        let result = self.frames(&mut used, visitor);
        self.done |= result.is_err();
        self.waiting.drain(..used);
        self.offset += used;
        result
    }

    fn frames(&mut self, used: &mut usize, visitor: &mut impl Visitor) -> Result<()> {
        while !self.done {
            let parsed = parse_frame(&self.waiting[*used..], self.offset + *used)
                .map_err(|e| e.at_tick(self.decoder.state.tick))?;
            let Parsed::Frame(frame, size) = parsed else { break };
            self.done = frame.is_stop();
            self.decoder.step(&frame, visitor)?;
            *used += size;
        }
        Ok(())
    }

    /// Call this after the last piece. If the file ends in the middle of something,
    /// that is an error, but everything before it was parsed.
    pub fn finish(&mut self) -> Result<()> {
        if std::mem::replace(&mut self.done, true) {
            return Ok(());
        }
        if self.offset == 0 {
            return parse_header(&self.waiting).map(|_| ());
        }
        match parse_frame(&self.waiting, self.offset)? {
            Parsed::Incomplete(what) if !self.waiting.is_empty() => {
                Err(ParseError::UnexpectedEof(what).at_tick(self.decoder.state.tick))
            }
            _ => Ok(()),
        }
    }
}

impl Decoder {
    fn new() -> Self {
        Decoder {
            state: DemoState { tick: -1, tick_interval: 1.0 / 64.0, ..Default::default() },
            class_id_bits: 0,
            baselines: Baselines::default(),
            event_types: EventTypes::default(),
            changes: Vec::new(),
            held_back: Vec::new(),
        }
    }

    fn step(&mut self, frame: &Frame, visitor: &mut impl Visitor) -> Result<()> {
        self.state.tick = frame.tick;
        self.frame(frame, visitor).map_err(|e| e.at_tick(frame.tick))
    }

    fn frame(&mut self, frame: &Frame, visitor: &mut impl Visitor) -> Result<()> {
        let Ok(command) = EDemoCommands::try_from(frame.command) else {
            // A command from a newer build. The size is known, so skip it.
            return Ok(());
        };
        match command {
            EDemoCommands::DemFileHeader => {
                self.state.header = decode(&frame.body()?, "file header")?;
            }
            EDemoCommands::DemSendTables => {
                let msg: CDemoSendTables = decode(&frame.body()?, "send tables")?;
                // The message is wrapped once more: a size and then the bytes.
                let mut r = BitReader::new(msg.data());
                let size = r.varint()? as usize;
                let msg = decode(&r.bytes(size)?, "flattened serializers")?;
                self.state.schema = Schema::build(&msg)?;
            }
            EDemoCommands::DemClassInfo => {
                self.class_info(decode(&frame.body()?, "class info")?)?;
            }
            EDemoCommands::DemPacket | EDemoCommands::DemSignonPacket => {
                if !(-1..=MAX_TICK).contains(&frame.tick) {
                    return Err(ParseError::malformed("packet", "impossible tick"));
                }
                let msg: CDemoPacket = decode(&frame.body()?, "packet")?;
                self.packet(msg.data(), visitor)?;
            }
            // FullPacket is a snapshot for jumping around in the demo. It has
            // nothing new for someone who reads from the start.
            _ => {}
        }
        Ok(())
    }

    fn class_info(&mut self, msg: CDemoClassInfo) -> Result<()> {
        self.state.classes.clear();
        for (i, class) in msg.classes.iter().enumerate() {
            if class.class_id() as usize != i {
                return Err(ParseError::malformed("class info", "class ids are not in order"));
            }
            let name = class.network_name();
            let serializer = self.state.schema.find(name).ok_or_else(|| {
                ParseError::malformed("class info", format!("no serializer for {name}"))
            })?;
            self.state.classes.push(Class { name: name.to_string(), serializer });
        }
        Ok(())
    }

    fn packet(&mut self, data: &[u8], visitor: &mut impl Visitor) -> Result<()> {
        let mut r = BitReader::new(data);
        self.held_back.clear();
        // Less than a byte left is padding.
        while r.bits_left() >= 8 {
            let id = r.ubitvar()? as i32;
            let size = r.varint32()? as usize;
            if !self.is_used(id) && !visitor.wanted_messages().contains(&id) {
                r.skip(size.saturating_mul(8))?;
                continue;
            }
            let body = r.bytes(size)?;
            self.message(id, body, visitor)?;
        }

        for item in std::mem::take(&mut self.held_back) {
            match item {
                HeldBack::Event(event) => visitor.event(&self.state, &event),
                HeldBack::Message(id, data) => visitor.message(&self.state, id, &data),
            }
        }
        self.state.packets += 1;
        visitor.packet_end(&self.state);
        Ok(())
    }

    fn is_used(&self, id: i32) -> bool {
        const USED: [i32; 7] = [
            SvcMessages::SvcServerInfo as i32,
            SvcMessages::SvcCreateStringTable as i32,
            SvcMessages::SvcUpdateStringTable as i32,
            SvcMessages::SvcClearAllStringTables as i32,
            SvcMessages::SvcPacketEntities as i32,
            EBaseGameEvents::GeSource1LegacyGameEventList as i32,
            EBaseGameEvents::GeSource1LegacyGameEvent as i32,
        ];
        USED.contains(&id)
    }

    fn message(&mut self, id: i32, body: Vec<u8>, visitor: &mut impl Visitor) -> Result<()> {
        const SERVER_INFO: i32 = SvcMessages::SvcServerInfo as i32;
        const CREATE_TABLE: i32 = SvcMessages::SvcCreateStringTable as i32;
        const UPDATE_TABLE: i32 = SvcMessages::SvcUpdateStringTable as i32;
        const CLEAR_TABLES: i32 = SvcMessages::SvcClearAllStringTables as i32;
        const ENTITIES: i32 = SvcMessages::SvcPacketEntities as i32;
        const EVENT_LIST: i32 = EBaseGameEvents::GeSource1LegacyGameEventList as i32;
        const EVENT: i32 = EBaseGameEvents::GeSource1LegacyGameEvent as i32;

        match id {
            SERVER_INFO => {
                let msg: CsvcMsgServerInfo = decode(&body, "server info")?;
                // Class ids are sent with just enough bits for the largest one.
                let classes = msg.max_classes().max(1) as u32;
                self.class_id_bits = classes.ilog2() + 1;
                if let Some(interval) = msg.tick_interval {
                    // From 10 to 1000 ticks per second. Also stops NaN.
                    if !(0.001..=0.1).contains(&interval) {
                        return Err(ParseError::malformed("server info", "impossible tick rate"));
                    }
                    self.state.tick_interval = interval;
                }
            }
            CREATE_TABLE => {
                let msg = decode(&body, "create string table")?;
                let change = self.state.tables.create(msg)?;
                self.table_changed(change)?;
            }
            UPDATE_TABLE => {
                let msg = decode(&body, "update string table")?;
                let change = self.state.tables.update(&msg)?;
                self.table_changed(change)?;
            }
            CLEAR_TABLES => self.state.tables.clear(),
            ENTITIES => {
                let msg: CsvcMsgPacketEntities = decode(&body, "packet entities")?;
                self.packet_entities(&msg, visitor)?;
            }
            EVENT_LIST => {
                let msg: CMsgSource1LegacyGameEventList = decode(&body, "event list")?;
                self.event_types.set(msg.descriptors);
            }
            EVENT => {
                let msg = decode(&body, "game event")?;
                let event = self.event_types.decode(msg, self.state.tick)?;
                self.held_back.push(HeldBack::Event(event));
            }
            _ => self.held_back.push(HeldBack::Message(id, body)),
        }
        Ok(())
    }

    fn table_changed(&mut self, change: TableChange) -> Result<()> {
        let Some(table) = self.state.tables.get(change.table) else { return Ok(()) };
        match table.name.as_str() {
            BASELINE_TABLE => {
                for &i in &change.entries {
                    self.baselines.set(&table.entries[i].key, &table.entries[i].value);
                }
            }
            USER_TABLE => {
                for &i in &change.entries {
                    let value = &table.entries[i].value;
                    if !value.is_empty() {
                        self.state.players.insert(i, decode(value, "player info")?);
                    }
                }
            }
            _ => {}
        }
        Ok(())
    }

    fn packet_entities(
        &mut self,
        msg: &CsvcMsgPacketEntities,
        visitor: &mut impl Visitor,
    ) -> Result<()> {
        self.changes.clear();
        let ctx = DecodeContext {
            schema: &self.state.schema,
            classes: &self.state.classes,
            class_id_bits: self.class_id_bits,
        };
        self.state.entities.apply(msg, &ctx, &mut self.baselines, &mut self.changes)?;
        for change in &self.changes {
            visitor.entity(&self.state, change);
        }
        Ok(())
    }
}
