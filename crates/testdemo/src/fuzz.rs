//! Breaks demo files on purpose.
//!
//! Changing random bytes of the file alone is not enough. Most of a demo is
//! compressed, so nearly every change ends in a snappy error and the code behind
//! it is never reached. So a file is taken apart first, a change is made in one of
//! the layers, and then it is packed again with correct sizes.

use crate::bits::BitWriter;
use crate::writer::DemoWriter;
use demo_parser::bits::BitReader;
use demo_parser::frame::FrameReader;
use demo_parser::proto::*;
use prost::Message;

/// A small random number generator (xorshift64*), so that a failure can be
/// repeated with its seed.
pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Self {
        // The state must not be 0, and similar seeds should not start alike.
        Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1)
    }

    pub fn number(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }

    /// 0 to `n` - 1, or 0 if `n` is 0.
    pub fn below(&mut self, n: usize) -> usize {
        ((self.number() >> 32) as usize) % n.max(1)
    }
}

/// Changes a few bytes: flips, extreme values, cuts, repeats.
pub fn damage(data: &mut Vec<u8>, rng: &mut Rng) {
    for _ in 0..=rng.below(4) {
        if data.is_empty() {
            data.push(rng.number() as u8);
        }
        let at = rng.below(data.len());
        match rng.below(8) {
            0 | 1 => data[at] ^= 1 << rng.below(8),
            2 => data[at] = rng.number() as u8,
            3 => {
                // Many formats break at the largest and smallest numbers.
                let end = (at + 1 + rng.below(8)).min(data.len());
                data[at..end].fill(if rng.below(2) == 0 { 0xFF } else { 0 });
            }
            4 => data.truncate(at),
            5 => {
                let end = (at + 1 + rng.below(16)).min(data.len());
                data.drain(at..end);
            }
            6 => {
                let end = (at + 1 + rng.below(16)).min(data.len());
                let copy = data[at..end].to_vec();
                data.splice(at..at, copy);
            }
            _ => {
                let new: Vec<u8> = (0..rng.below(8)).map(|_| rng.number() as u8).collect();
                data.splice(at..at, new);
            }
        }
    }
}

/// A demo taken apart into frames, and packets into messages.
pub struct Parts {
    frames: Vec<Part>,
}

enum Part {
    Other { command: i32, tick: i32, body: Vec<u8> },
    Packet { tick: i32, messages: Vec<(i32, Vec<u8>)> },
}

impl Parts {
    /// Stops at the first thing that can't be read. `max_frames` keeps real demos
    /// small enough to run many times.
    pub fn new(file: &[u8], max_frames: usize) -> Self {
        let mut frames = Vec::new();
        let reader = FrameReader::new(file).into_iter().flatten().map_while(Result::ok);
        for frame in reader.take(max_frames) {
            let Ok(body) = frame.body() else { break };
            let (command, tick, body) = (frame.command, frame.tick, body.into_owned());
            let is_packet = command == EDemoCommands::DemPacket as i32
                || command == EDemoCommands::DemSignonPacket as i32;
            match CDemoPacket::decode(&body[..]) {
                Ok(packet) if is_packet => {
                    frames.push(Part::Packet { tick, messages: split(packet.data()) });
                }
                _ => frames.push(Part::Other { command, tick, body }),
            }
        }
        Parts { frames }
    }

    /// Packs everything again, with some random damage.
    pub fn damaged(&self, rng: &mut Rng) -> Vec<u8> {
        // What a packet looks like depends on what comes first in the file, so
        // half of the time the damage goes there.
        let range = if rng.below(2) == 0 { self.frames.len() } else { 8 };
        let target = rng.below(range.min(self.frames.len()));
        let mut file = DemoWriter::default();
        for (i, part) in self.frames.iter().enumerate() {
            let hit = i == target || rng.below(500) == 0;
            match part {
                Part::Other { command, tick, body } => {
                    let mut body = body.clone();
                    if hit {
                        damage(&mut body, rng);
                    }
                    file.frame_raw(*command, *tick, &body);
                }
                Part::Packet { tick, messages } if hit => {
                    let mut messages = messages.clone();
                    if !messages.is_empty() {
                        let at = rng.below(messages.len());
                        damage_message(&mut messages[at], rng);
                    }
                    let tick = if rng.below(20) == 0 { rng.number() as i32 } else { *tick };
                    file.packet(tick, &messages);
                }
                Part::Packet { tick, messages } => file.packet(*tick, messages),
            }
        }
        let mut out = file.finish();
        if rng.below(20) == 0 {
            damage(&mut out, rng);
        }
        out
    }
}

/// Damages a message, or only the bit stream inside, so that the protobuf around
/// it stays correct and the damage gets past the protobuf decoder.
fn damage_message((id, body): &mut (i32, Vec<u8>), rng: &mut Rng) {
    if rng.below(4) != 0 {
        if *id == SvcMessages::SvcPacketEntities as i32 {
            if let Ok(mut msg) = CsvcMsgPacketEntities::decode(&body[..]) {
                damage(msg.entity_data.get_or_insert_default(), rng);
                *body = msg.encode_to_vec();
                return;
            }
        }
        if *id == SvcMessages::SvcCreateStringTable as i32 {
            if let Ok(mut msg) = CsvcMsgCreateStringTable::decode(&body[..]) {
                damage(msg.string_data.get_or_insert_default(), rng);
                *body = msg.encode_to_vec();
                return;
            }
        }
    }
    damage(body, rng);
}

fn split(data: &[u8]) -> Vec<(i32, Vec<u8>)> {
    let mut r = BitReader::new(data);
    let mut out = Vec::new();
    while r.bits_left() >= 8 {
        let mut one = || Some((r.ubitvar().ok()?, r.varint32().ok()?));
        let Some((id, size)) = one() else { break };
        let Ok(body) = r.bytes(size as usize) else { break };
        out.push((id as i32, body));
    }
    out
}

/// A list of bits that means nothing.
pub fn noise(rng: &mut Rng, bytes: usize) -> Vec<u8> {
    let mut w = BitWriter::default();
    (0..bytes).for_each(|_| w.bits(rng.number(), 8));
    w.finish()
}
