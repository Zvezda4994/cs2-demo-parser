//! Send tables: what fields each entity class has and how they are encoded.
//!
//! A "serializer" is the game's name for a struct with networked fields. Fields
//! can contain other serializers, so together they form a tree. Serializers
//! point at each other by index, so one that contains itself is not a problem.

use crate::bits::BitReader;
use crate::error::{ParseError, Result};
use crate::fieldpath::{FieldPath, MAX_DEPTH};
use crate::proto::{CsvcMsgFlattenedSerializer, ProtoFlattenedSerializerFieldT};
use crate::quantized::QuantizedFloat;
use crate::value::Value;
use std::collections::HashMap;

/// Limit for the fields of all serializers together. Real demos have 17,500.
/// Serializers can share fields, so a small message could ask for a lot of copies.
const MAX_FIELDS: usize = 1 << 19;

/// How to read one value from the bit stream.
#[derive(Debug, Clone, PartialEq)]
pub enum Decoder {
    Bool,
    Unsigned,
    Signed,
    /// An unsigned varint that is one higher than the value, so that -1, which
    /// often means "none", is sent as 0.
    MinusOne,
    /// Exactly 8 bits.
    Fixed8,
    SignedFixed8,
    Fixed64,
    String,
    Float(FloatDecoder),
    Vec2(FloatDecoder),
    Vec3(FloatDecoder),
    /// This many floats in a row.
    Floats(usize, FloatDecoder),
    /// A size and then that many bytes.
    Bytes,
    /// Unit vector where z is worked out from x and y.
    Normal,
    /// Pitch and yaw with this many bits. Roll is always 0.
    AnglePitchYaw(u32),
    /// Three angles with this many bits each.
    AngleFixed(u32),
    /// Three flag bits, then 20 bits for each part that is not 0.
    AnglePrecise,
    /// Three flag bits, then a coord for each part that is not 0.
    AngleCoord,
}

#[derive(Debug, Clone, PartialEq)]
pub enum FloatDecoder {
    Raw,
    Coord,
    /// A time as a number of ticks, 64 ticks per second.
    SimTime,
    Quantized(QuantizedFloat),
}

impl FloatDecoder {
    #[inline]
    fn read(&self, r: &mut BitReader) -> Result<f32> {
        match self {
            FloatDecoder::Raw => r.f32(),
            FloatDecoder::Coord => r.coord(),
            FloatDecoder::SimTime => Ok(r.varint()? as f32 / 64.0),
            FloatDecoder::Quantized(q) => q.decode(r),
        }
    }
}

impl Decoder {
    #[inline]
    pub fn read(&self, r: &mut BitReader) -> Result<Value> {
        Ok(match self {
            Decoder::Bool => Value::Bool(r.bool()?),
            Decoder::Unsigned => Value::U64(r.varint()?),
            Decoder::Signed => Value::I64(r.signed_varint()?),
            Decoder::MinusOne => Value::I64((r.varint()? as i64).wrapping_sub(1)),
            Decoder::Fixed8 => Value::U64(r.bits(8)?.into()),
            Decoder::SignedFixed8 => Value::I64((r.bits(8)? as i8).into()),
            Decoder::Fixed64 => Value::U64(r.fixed64()?),
            Decoder::String => Value::Str(String::from_utf8_lossy(&r.c_string()?).into()),
            Decoder::Float(f) => Value::F32(f.read(r)?),
            Decoder::Vec2(f) => Value::Vec2([f.read(r)?, f.read(r)?]),
            Decoder::Vec3(f) => Value::Vec3([f.read(r)?, f.read(r)?, f.read(r)?]),
            Decoder::Floats(count, f) => {
                Value::Floats((0..*count).map(|_| f.read(r)).collect::<Result<_>>()?)
            }
            Decoder::Bytes => {
                let size = r.varint()?.min(usize::MAX as u64) as usize;
                Value::Bytes(r.bytes(size)?.into())
            }
            Decoder::Normal => Value::Vec3(r.normal_vec3()?),
            Decoder::AnglePitchYaw(bits) => Value::Vec3([r.angle(*bits)?, r.angle(*bits)?, 0.0]),
            Decoder::AngleFixed(bits) => {
                Value::Vec3([r.angle(*bits)?, r.angle(*bits)?, r.angle(*bits)?])
            }
            Decoder::AnglePrecise => read_parts(r, |r| Ok(r.angle(20)? - 180.0))?,
            Decoder::AngleCoord => read_parts(r, |r| r.coord())?,
        })
    }
}

/// Reads three flag bits, then a value for each flag that is set.
fn read_parts(r: &mut BitReader, read: impl Fn(&mut BitReader) -> Result<f32>) -> Result<Value> {
    let present = [r.bool()?, r.bool()?, r.bool()?];
    let mut out = [0.0; 3];
    for (value, present) in out.iter_mut().zip(present) {
        if present {
            *value = read(r)?;
        }
    }
    Ok(Value::Vec3(out))
}

/// The structure of a field. See the table in SPEC.md.
#[derive(Debug, Clone, PartialEq)]
pub enum Shape {
    Simple(Decoder),
    FixedArray(Decoder),
    /// A nested struct. If the field can hold different types, the server
    /// sends a number after the "is present" bit: 0 for `serializer`, n for
    /// `alternatives[n - 1]`.
    FixedTable {
        serializer: usize,
        alternatives: Vec<usize>,
    },
    VariableArray(Decoder),
    VariableTable {
        serializer: usize,
    },
}

#[derive(Debug, Clone)]
pub struct Field {
    pub name: String,
    pub type_name: String,
    pub shape: Shape,
}

#[derive(Debug, Clone)]
pub struct Serializer {
    pub name: String,
    pub version: i32,
    pub fields: Vec<Field>,
}

#[derive(Debug, Default)]
pub struct Schema {
    pub serializers: Vec<Serializer>,
    by_name: HashMap<String, usize>,
}

/// A type name taken apart, for example `CUtlVector< CHandle< CBaseEntity > >`.
#[derive(Debug, PartialEq)]
struct TypeName<'a> {
    base: &'a str,
    /// The part between the outer angle brackets.
    inner: Option<&'a str>,
    pointer: bool,
    /// True for `type[N]`.
    array: bool,
}

impl<'a> TypeName<'a> {
    fn parse(name: &'a str) -> Self {
        let mut rest = name.trim();
        let array = rest.ends_with(']');
        if array {
            rest = rest.rsplit_once('[').map_or(rest, |(before, _)| before.trim_end());
        }
        let pointer = rest.ends_with('*');
        if pointer {
            rest = rest.trim_end_matches('*').trim_end();
        }
        let (base, inner) = match (rest.split_once('<'), rest.ends_with('>')) {
            (Some((base, inner)), true) => (base.trim(), Some(inner[..inner.len() - 1].trim())),
            _ => (rest, None),
        };
        TypeName { base, inner, pointer, array }
    }
}

/// Struct types that are sent like a pointer although the type name has no `*`.
const POINTER_TYPES: [&str; 7] = [
    "CBodyComponent",
    "CBodyComponentDCGBaseAnimating",
    "CBodyComponentBaseAnimating",
    "CLightComponent",
    "CPhysicsComponent",
    "CRenderComponent",
    "CPlayerLocalData",
];

const VECTOR_TYPES: [&str; 3] =
    ["CUtlVector", "CNetworkUtlVectorBase", "CUtlVectorEmbeddedNetworkVar"];

/// Encoding details that the schema has next to the type name.
struct Encoding<'a> {
    encoder: &'a str,
    /// Name of the function that the game uses to write the value.
    writer: &'a str,
    bits: i32,
    flags: u32,
    low: f32,
    high: f32,
    signed_enum: bool,
}

impl Encoding<'_> {
    fn float(&self) -> FloatDecoder {
        if self.encoder == "coord" {
            return FloatDecoder::Coord;
        }
        if self.writer.ends_with("imulationTimeSerializer") || self.writer == "animTimeSerializer" {
            return FloatDecoder::SimTime;
        }
        if self.bits <= 0 || self.bits >= 32 {
            FloatDecoder::Raw
        } else {
            FloatDecoder::Quantized(QuantizedFloat::new(
                self.bits as u32,
                self.flags,
                self.low,
                self.high,
            ))
        }
    }

    fn angles(&self) -> Decoder {
        let bits = self.bits.max(0) as u32;
        match self.encoder {
            "qangle_pitch_yaw" if (1..32).contains(&bits) => Decoder::AnglePitchYaw(bits),
            "qangle_precise" => Decoder::AnglePrecise,
            _ if bits >= 32 => Decoder::Vec3(FloatDecoder::Raw),
            _ if bits > 0 => Decoder::AngleFixed(bits),
            _ => Decoder::AngleCoord,
        }
    }

    fn decoder(&self, base: &str) -> Decoder {
        match self.encoder {
            "fixed8" if base == "int8" => return Decoder::SignedFixed8,
            "fixed8" => return Decoder::Fixed8,
            "fixed64" => return Decoder::Fixed64,
            _ => {}
        }
        if self.writer == "minusone" {
            return Decoder::MinusOne;
        }
        match base {
            "bool" => Decoder::Bool,
            "int8" | "int16" | "int32" | "int64" | "CEntityIndex" | "CPlayerSlot" => {
                Decoder::Signed
            }
            "char" | "CUtlString" | "CUtlSymbolLarge" | "CGlobalSymbol" => Decoder::String,
            "CUtlBinaryBlock" => Decoder::Bytes,
            "float32" | "CNetworkedQuantizedFloat" => Decoder::Float(self.float()),
            "GameTime_t" => Decoder::Float(FloatDecoder::Raw),
            "Vector" | "VectorWS" if self.encoder == "normal" => Decoder::Normal,
            "Vector" | "VectorWS" => Decoder::Vec3(self.float()),
            "Vector2D" => Decoder::Vec2(self.float()),
            "Vector4D" | "Quaternion" => Decoder::Floats(4, self.float()),
            // Position and angles.
            "CTransform" => Decoder::Floats(6, self.float()),
            "QAngle" => self.angles(),
            _ if self.signed_enum => Decoder::Signed,
            // Unsigned integers, enums, handles, colors, string tokens. They are
            // all sent as a varint.
            _ => Decoder::Unsigned,
        }
    }
}

impl Schema {
    pub fn build(msg: &CsvcMsgFlattenedSerializer) -> Result<Self> {
        let symbol = |sym: Option<i32>| -> Result<&str> {
            let Some(sym) = sym else { return Ok("") };
            msg.symbols
                .get(sym as usize)
                .map(String::as_str)
                .ok_or_else(|| ParseError::malformed("send tables", format!("no symbol {sym}")))
        };

        let mut index = HashMap::new();
        let mut by_name = HashMap::new();
        for (i, s) in msg.serializers.iter().enumerate() {
            let name = symbol(s.serializer_name_sym)?;
            index.insert((name, s.serializer_version()), i);
            by_name.insert(name.to_string(), i);
        }
        let find = |name: &str, version: i32| {
            index.get(&(name, version)).copied().ok_or_else(|| {
                ParseError::malformed("send tables", format!("no serializer {name} v{version}"))
            })
        };

        let count: usize = msg.serializers.iter().map(|s| s.fields_index.len()).sum();
        if count > MAX_FIELDS {
            return Err(ParseError::TooLarge("number of fields", count as u64));
        }

        // Many serializers share the same fields, so build each field once.
        let fields = msg
            .fields
            .iter()
            .map(|f| build_field(f, &symbol, &find))
            .collect::<Result<Vec<Field>>>()?;

        let serializers = msg
            .serializers
            .iter()
            .map(|s| {
                let own = s.fields_index.iter().map(|&i| {
                    fields.get(i as usize).cloned().ok_or_else(|| {
                        ParseError::malformed("send tables", format!("no field {i}"))
                    })
                });
                Ok(Serializer {
                    name: symbol(s.serializer_name_sym)?.to_string(),
                    version: s.serializer_version(),
                    fields: own.collect::<Result<_>>()?,
                })
            })
            .collect::<Result<_>>()?;
        Ok(Schema { serializers, by_name })
    }

    pub fn find(&self, name: &str) -> Option<usize> {
        self.by_name.get(name).copied()
    }

    /// Turns a name such as `m_pWeaponServices.m_hMyWeapons.0` into a path.
    /// Where a field can hold different types, the first one that has the rest
    /// of the name is used.
    pub fn path(&self, serializer: usize, name: &str) -> Option<FieldPath> {
        let names: Vec<&str> = name.split('.').collect();
        let mut path = Vec::with_capacity(MAX_DEPTH);
        self.find_path(serializer, &names, &mut path).then(|| FieldPath::new(&path))?
    }

    fn find_path(&self, serializer: usize, names: &[&str], path: &mut Vec<i32>) -> bool {
        let (Some(serializer), [name, rest @ ..]) = (self.serializers.get(serializer), names)
        else {
            return false;
        };
        let Some(at) = serializer.fields.iter().position(|f| f.name == *name) else {
            return false;
        };
        path.push(at as i32);
        if rest.is_empty() {
            return true;
        }
        let before = path.len();
        let found = match &serializer.fields[at].shape {
            Shape::Simple(_) => false,
            Shape::FixedArray(_) | Shape::VariableArray(_) => match rest {
                [index] => index.parse().map(|i| path.push(i)).is_ok(),
                _ => false,
            },
            Shape::FixedTable { serializer, alternatives } => {
                std::iter::once(serializer).chain(alternatives).any(|&s| {
                    path.truncate(before);
                    self.find_path(s, rest, path)
                })
            }
            Shape::VariableTable { serializer } => match rest {
                [index, rest @ ..] if !rest.is_empty() => {
                    index.parse().map(|i| path.push(i)).is_ok()
                        && self.find_path(*serializer, rest, path)
                }
                _ => false,
            },
        };
        if !found {
            path.truncate(before - 1);
        }
        found
    }
}

fn build_field<'m>(
    f: &ProtoFlattenedSerializerFieldT,
    symbol: &impl Fn(Option<i32>) -> Result<&'m str>,
    find: &impl Fn(&str, i32) -> Result<usize>,
) -> Result<Field> {
    let name = symbol(f.var_name_sym)?;
    let type_name = symbol(f.var_type_sym)?;
    let encoding = Encoding {
        encoder: symbol(f.var_encoder_sym)?,
        writer: symbol(f.var_serializer_sym)?,
        bits: f.bit_count(),
        flags: f.encode_flags() as u32,
        low: f.low_value(),
        high: f.high_value.unwrap_or(1.0),
        signed_enum: f.var_enum_info.as_ref().is_some_and(|e| e.is_signed_enum()),
    };
    let ty = TypeName::parse(type_name);

    let shape = if f.field_serializer_name_sym.is_some() {
        let serializer = find(symbol(f.field_serializer_name_sym)?, f.field_serializer_version())?;
        if ty.pointer || POINTER_TYPES.contains(&ty.base) {
            let alternatives = f
                .polymorphic_types
                .iter()
                .map(|p| {
                    find(
                        symbol(p.polymorphic_field_serializer_name_sym)?,
                        p.polymorphic_field_serializer_version(),
                    )
                })
                .collect::<Result<_>>()?;
            Shape::FixedTable { serializer, alternatives }
        } else {
            Shape::VariableTable { serializer }
        }
    } else if ty.array && ty.base != "char" {
        Shape::FixedArray(encoding.decoder(ty.base))
    } else if VECTOR_TYPES.contains(&ty.base) {
        let element = TypeName::parse(ty.inner.unwrap_or(""));
        Shape::VariableArray(encoding.decoder(element.base))
    } else {
        Shape::Simple(encoding.decoder(ty.base))
    };
    Ok(Field { name: name.to_string(), type_name: type_name.to_string(), shape })
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn type_names() {
        let t = TypeName::parse("CNetworkUtlVectorBase< CHandle< CBasePlayerWeapon > >");
        assert_eq!(t.base, "CNetworkUtlVectorBase");
        assert_eq!(t.inner, Some("CHandle< CBasePlayerWeapon >"));
        assert_eq!(TypeName::parse(t.inner.unwrap()).base, "CHandle");

        let t = TypeName::parse("uint8[64]");
        assert_eq!((t.base, t.array, t.pointer), ("uint8", true, false));
        let t = TypeName::parse("CEntityIdentity*");
        assert_eq!((t.base, t.array, t.pointer), ("CEntityIdentity", false, true));
        assert_eq!(TypeName::parse("").base, "");
        assert_eq!(TypeName::parse("<>").inner, Some(""));
        assert_eq!(TypeName::parse(">").base, ">");
    }

    #[test]
    fn bad_symbol_is_an_error() {
        let msg = CsvcMsgFlattenedSerializer {
            fields: vec![ProtoFlattenedSerializerFieldT {
                var_name_sym: Some(-5),
                ..Default::default()
            }],
            ..Default::default()
        };
        assert!(Schema::build(&msg).is_err());
    }
}
