//! Prints the send tables of a demo: every serializer with its fields.
//!
//! cargo run --release --example schema -- match.dem [serializer name]

use demo_parser::proto::{CDemoSendTables, CsvcMsgFlattenedSerializer, EDemoCommands};
use demo_parser::{bits::BitReader, frame::FrameReader, schema::Schema};
use prost::Message;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args().skip(1);
    let path = args.next().ok_or("usage: schema <demo> [serializer]")?;
    let wanted = args.next();
    let data = std::fs::read(path)?;
    for frame in FrameReader::new(&data)? {
        let frame = frame?;
        if frame.command != EDemoCommands::DemSendTables as i32 {
            continue;
        }
        let msg = CDemoSendTables::decode(&*frame.body()?)?;
        let mut r = BitReader::new(msg.data());
        let size = r.varint()? as usize;
        let msg = CsvcMsgFlattenedSerializer::decode(&*r.bytes(size)?)?;
        let schema = Schema::build(&msg)?;
        let symbol = |s: Option<i32>| s.and_then(|s| msg.symbols.get(s as usize)).map_or("", |s| s);
        for (s, raw) in schema.serializers.iter().zip(&msg.serializers) {
            if wanted.as_ref().is_some_and(|w| *w != s.name) {
                continue;
            }
            println!("{} v{}", s.name, s.version);
            for (i, (f, &at)) in s.fields.iter().zip(&raw.fields_index).enumerate() {
                let raw = &msg.fields[at as usize];
                println!(
                    "  {i:3} {} | {} | enc={} bits={:?} flags={:?} range={:?}..{:?} ser={} enum={:?} poly={} | {:?}",
                    f.name,
                    f.type_name,
                    symbol(raw.var_encoder_sym),
                    raw.bit_count,
                    raw.encode_flags,
                    raw.low_value,
                    raw.high_value,
                    symbol(raw.var_serializer_sym),
                    raw.var_enum_info,
                    raw.polymorphic_types.len(),
                    f.shape
                );
            }
        }
    }
    Ok(())
}
