//! Writes the layers of a demo file: frames, packets, string tables, entity
//! updates. This is only for tests, so it always picks the simplest encoding.

use crate::bits::BitWriter;
use demo_parser::proto::*;
use demo_parser::schema::Schema;
use demo_parser::FieldPath;
use prost::Message;

const MAGIC: &[u8] = b"PBDEMS2\0";

/// The type of a field in the schema.
#[derive(Clone, Copy)]
pub struct Field {
    pub name: &'static str,
    pub type_name: &'static str,
    /// Name of the function that writes the value, or empty.
    pub writer: &'static str,
    /// Name of the struct inside this field, or empty.
    pub inside: &'static str,
}

pub const fn field(name: &'static str, type_name: &'static str) -> Field {
    Field { name, type_name, writer: "", inside: "" }
}

pub const fn table(name: &'static str, type_name: &'static str, inside: &'static str) -> Field {
    Field { name, type_name, writer: "", inside }
}

/// A value in the encoding that its field has in the schema.
#[derive(Clone, Debug, PartialEq)]
pub enum Val {
    Bool(bool),
    Unsigned(u64),
    Signed(i64),
    /// Written with the "minusone" function.
    MinusOne(i64),
    Float(f32),
    Vec3([f32; 3]),
    Str(&'static str),
    /// A nested struct is there.
    Present,
}

impl Val {
    fn write(&self, w: &mut BitWriter) {
        match self {
            Val::Bool(v) => w.bool(*v),
            Val::Unsigned(v) => w.varint(*v),
            Val::Signed(v) => w.signed_varint(*v),
            Val::MinusOne(v) => w.varint((v + 1) as u64),
            Val::Float(v) => w.bits(v.to_bits().into(), 32),
            Val::Vec3(v) => v.iter().for_each(|v| w.bits(v.to_bits().into(), 32)),
            Val::Str(v) => w.string(v),
            Val::Present => w.bool(true),
        }
    }
}

/// Builds the message with the structure of all classes.
pub fn send_tables(serializers: &[(&'static str, &[Field])]) -> CsvcMsgFlattenedSerializer {
    let mut msg = CsvcMsgFlattenedSerializer::default();
    fn symbol(msg: &mut CsvcMsgFlattenedSerializer, s: &str) -> Option<i32> {
        if s.is_empty() {
            return None;
        }
        let at = msg.symbols.iter().position(|x| x == s).unwrap_or_else(|| {
            msg.symbols.push(s.to_string());
            msg.symbols.len() - 1
        });
        Some(at as i32)
    }
    for (name, fields) in serializers {
        let mut fields_index = Vec::new();
        for f in *fields {
            let field = ProtoFlattenedSerializerFieldT {
                var_name_sym: symbol(&mut msg, f.name),
                var_type_sym: symbol(&mut msg, f.type_name),
                var_serializer_sym: symbol(&mut msg, f.writer),
                field_serializer_name_sym: symbol(&mut msg, f.inside),
                bit_count: Some(if f.type_name == "QAngle" { 32 } else { 0 }),
                ..Default::default()
            };
            fields_index.push(msg.fields.len() as i32);
            msg.fields.push(field);
        }
        let serializer = ProtoFlattenedSerializerT {
            serializer_name_sym: symbol(&mut msg, name),
            serializer_version: Some(0),
            fields_index,
        };
        msg.serializers.push(serializer);
    }
    msg
}

/// Writes a list of (path, value). The game has 40 operations for paths. Two of
/// them can express every change, so I only use those and the two most common.
/// The codes come out of the game's Huffman tree. They are written down here,
/// not taken from the parser, so that a test fails if the tree changes.
pub fn write_fields(w: &mut BitWriter, fields: &[(FieldPath, Val)]) {
    const PLUS_ONE: &str = "0";
    const FINISH: &str = "10";
    const PUSH_N_AND_CHANGE: &str = "110111011";
    const POP_N_AND_CHANGE: &str = "1101100011000000";

    let mut last: Vec<i32> = vec![-1];
    for (path, _) in fields {
        let next = path.parts();
        let grown = next.len().saturating_sub(last.len());
        let same = last.len().min(next.len());
        if last.len() == 1 && next.len() == 1 && next[0] == last[0] + 1 {
            w.code(PLUS_ONE);
        } else if grown > 0 {
            w.code(PUSH_N_AND_CHANGE);
            for (old, new) in last.iter().zip(next) {
                w.bool(old != new);
                if old != new {
                    w.signed_varint(i64::from(new - old) - 1);
                }
            }
            w.ubitvar(grown as u32);
            next[same..].iter().for_each(|&i| w.ubitvar_fp(i as u32));
        } else {
            w.code(POP_N_AND_CHANGE);
            w.ubitvar_fp((last.len() - same) as u32);
            for (old, new) in last.iter().zip(next) {
                w.bool(old != new);
                if old != new {
                    w.signed_varint((new - old).into());
                }
            }
        }
        last = next.to_vec();
    }
    w.code(FINISH);
    for (_, value) in fields {
        value.write(w);
    }
}

/// What happens to one entity in a packet.
#[derive(Clone)]
pub enum Change {
    Create { class: usize, serial: u32 },
    Update,
    Delete,
}

pub type EntityUpdate = (usize, Change, Vec<(FieldPath, Val)>);

/// `updates` has to be sorted by entity index.
pub fn packet_entities(updates: &[EntityUpdate], class_id_bits: u32) -> CsvcMsgPacketEntities {
    let mut w = BitWriter::default();
    let mut next = 0;
    for (index, change, fields) in updates {
        w.ubitvar((index - next) as u32);
        next = index + 1;
        match change {
            Change::Create { class, serial } => {
                w.code("01");
                w.bits(*class as u64, class_id_bits);
                w.bits((*serial).into(), 17);
                w.varint(0);
                write_fields(&mut w, fields);
            }
            Change::Update => {
                w.code("00");
                write_fields(&mut w, fields);
            }
            Change::Delete => w.code("11"),
        }
    }
    CsvcMsgPacketEntities {
        updated_entries: Some(updates.len() as i32),
        entity_data: Some(w.finish()),
        ..Default::default()
    }
}

pub fn create_string_table(name: &str, entries: &[(String, Vec<u8>)]) -> CsvcMsgCreateStringTable {
    let mut w = BitWriter::default();
    for (key, value) in entries {
        w.code("1"); // the next index
        w.code("1"); // has a key
        w.code("0"); // that does not borrow from an earlier one
        w.string(key);
        w.code("1"); // has a value
        w.ubitvar(value.len() as u32);
        w.bytes(value);
    }
    CsvcMsgCreateStringTable {
        name: Some(name.to_string()),
        num_entries: Some(entries.len() as i32),
        using_varint_bitcounts: Some(true),
        string_data: Some(w.finish()),
        ..Default::default()
    }
}

/// The file itself.
pub struct DemoWriter {
    out: Vec<u8>,
}

impl Default for DemoWriter {
    fn default() -> Self {
        let mut out = MAGIC.to_vec();
        out.extend_from_slice(&[0; 8]);
        DemoWriter { out }
    }
}

impl DemoWriter {
    pub fn frame(&mut self, command: EDemoCommands, tick: i32, body: &[u8]) {
        self.frame_raw(command as i32, tick, body);
    }

    pub fn frame_raw(&mut self, command: i32, tick: i32, body: &[u8]) {
        let packed = snap::raw::Encoder::new().compress_vec(body).unwrap_or_default();
        // Like the game: compress only if it helps.
        let smaller = !packed.is_empty() && packed.len() < body.len();
        let (flag, body) =
            if smaller { (EDemoCommands::DemIsCompressed as u64, &packed[..]) } else { (0, body) };
        let mut w = BitWriter::default();
        w.varint(u64::from(command as u32) | flag);
        w.varint((tick as u32).into());
        w.varint(body.len() as u64);
        self.out.extend(w.finish());
        self.out.extend_from_slice(body);
    }

    pub fn send_tables(&mut self, msg: &CsvcMsgFlattenedSerializer) {
        let mut w = BitWriter::default();
        let body = msg.encode_to_vec();
        w.varint(body.len() as u64);
        w.bytes(&body);
        let msg = CDemoSendTables { data: Some(w.finish()) };
        self.frame(EDemoCommands::DemSendTables, -1, &msg.encode_to_vec());
    }

    pub fn class_info(&mut self, names: &[&str]) {
        let classes = names.iter().enumerate().map(|(i, name)| c_demo_class_info::ClassT {
            class_id: Some(i as i32),
            network_name: Some(name.to_string()),
            table_name: None,
        });
        let msg = CDemoClassInfo { classes: classes.collect() };
        self.frame(EDemoCommands::DemClassInfo, -1, &msg.encode_to_vec());
    }

    /// A packet with (message id, message bytes).
    pub fn packet(&mut self, tick: i32, messages: &[(i32, Vec<u8>)]) {
        let mut w = BitWriter::default();
        for (id, body) in messages {
            w.ubitvar(*id as u32);
            w.varint(body.len() as u64);
            w.bytes(body);
        }
        let msg = CDemoPacket { data: Some(w.finish()) };
        self.frame(EDemoCommands::DemPacket, tick, &msg.encode_to_vec());
    }

    pub fn finish(mut self) -> Vec<u8> {
        self.frame(EDemoCommands::DemStop, 0, &[]);
        self.out
    }
}

/// The schema as the parser sees it. Used to look up field paths by name.
pub fn schema(msg: &CsvcMsgFlattenedSerializer) -> demo_parser::Result<Schema> {
    Schema::build(msg)
}
