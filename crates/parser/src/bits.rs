//! Reads values that are not aligned to bytes.
//!
//! Source 2 packs most of its network data into bit streams. The first bit is
//! the lowest bit of the first byte.

use crate::error::{ParseError, Result};

#[derive(Clone, Debug)]
pub struct BitReader<'a> {
    data: &'a [u8],
    /// Position in bits from the start of `data`.
    pos: usize,
}

/// The longest string I accept from a bit stream. Real ones are far shorter.
const MAX_STRING: usize = 1 << 16;

impl<'a> BitReader<'a> {
    pub fn new(data: &'a [u8]) -> Self {
        BitReader { data, pos: 0 }
    }

    pub fn position(&self) -> usize {
        self.pos
    }

    pub fn bits_left(&self) -> usize {
        self.data.len() * 8 - self.pos
    }

    /// Returns the next bits without moving. At least 57 bits are valid if the
    /// stream has that many. Bits past the end are zero.
    #[inline]
    pub(crate) fn peek(&self) -> u64 {
        let byte = self.pos / 8;
        let word = match self.data.get(byte..byte + 8) {
            // The common case: 8 bytes are left, so load them at once.
            Some(chunk) => {
                let mut buf = [0u8; 8];
                buf.copy_from_slice(chunk);
                u64::from_le_bytes(buf)
            }
            None => {
                let tail = self.data.get(byte..).unwrap_or(&[]);
                let mut buf = [0u8; 8];
                buf[..tail.len()].copy_from_slice(tail);
                u64::from_le_bytes(buf)
            }
        };
        word >> (self.pos % 8)
    }

    #[inline]
    pub(crate) fn skip(&mut self, bits: usize) -> Result<()> {
        if bits > self.bits_left() {
            return Err(ParseError::BitOverrun);
        }
        self.pos += bits;
        Ok(())
    }

    /// Reads up to 32 bits.
    #[inline]
    pub fn bits(&mut self, count: u32) -> Result<u32> {
        debug_assert!(count <= 32);
        let word = self.peek();
        self.skip(count as usize)?;
        Ok((word & ((1u64 << count) - 1)) as u32)
    }

    #[inline]
    pub fn bool(&mut self) -> Result<bool> {
        Ok(self.bits(1)? != 0)
    }

    pub fn f32(&mut self) -> Result<f32> {
        Ok(f32::from_bits(self.bits(32)?))
    }

    pub fn fixed64(&mut self) -> Result<u64> {
        let low = u64::from(self.bits(32)?);
        let high = u64::from(self.bits(32)?);
        Ok(low | (high << 32))
    }

    /// Reads an unsigned varint: 7 bits per byte, top bit means there is more.
    #[inline]
    pub fn varint(&mut self) -> Result<u64> {
        let mut value = 0u64;
        for shift in (0..64).step_by(7) {
            let byte = self.bits(8)?;
            // The tenth byte only has room for one bit. The shift drops the rest.
            value |= u64::from(byte & 0x7F) << shift;
            if byte & 0x80 == 0 {
                return Ok(value);
            }
        }
        Err(ParseError::malformed("varint", "longer than 10 bytes"))
    }

    pub fn varint32(&mut self) -> Result<u32> {
        Ok(self.varint()? as u32)
    }

    /// Reads a zigzag varint, where 0, 1, 2, 3 mean 0, -1, 1, -2.
    #[inline]
    pub fn signed_varint(&mut self) -> Result<i64> {
        let raw = self.varint()?;
        Ok((raw >> 1) as i64 ^ -((raw & 1) as i64))
    }

    /// Reads a 6 bit value that can say that 4, 8 or 28 more bits follow.
    #[inline]
    pub fn ubitvar(&mut self) -> Result<u32> {
        let first = self.bits(6)?;
        let low = first & 0xF;
        let extra = match first >> 4 {
            0 => return Ok(low),
            1 => 4,
            2 => 8,
            _ => 28,
        };
        Ok(low | (self.bits(extra)? << 4))
    }

    /// The variant of `ubitvar` that field paths use.
    #[inline]
    pub fn ubitvar_fp(&mut self) -> Result<i32> {
        for width in [2, 4, 10, 17] {
            if self.bool()? {
                return Ok(self.bits(width)? as i32);
            }
        }
        Ok(self.bits(31)? as i32)
    }

    /// Reads a world coordinate with 1/32 unit precision.
    pub fn coord(&mut self) -> Result<f32> {
        let has_int = self.bool()?;
        let has_frac = self.bool()?;
        if !has_int && !has_frac {
            return Ok(0.0);
        }
        let negative = self.bool()?;
        let int = if has_int { self.bits(14)? + 1 } else { 0 };
        let frac = if has_frac { self.bits(5)? } else { 0 };
        let value = int as f32 + frac as f32 / 32.0;
        Ok(if negative { -value } else { value })
    }

    /// Reads an angle in degrees, 0 to 360.
    pub fn angle(&mut self, bits: u32) -> Result<f32> {
        let raw = self.bits(bits)?;
        Ok((f64::from(raw) * 360.0 / (1u64 << bits) as f64) as f32)
    }

    /// Reads one part of a unit vector.
    pub fn normal(&mut self) -> Result<f32> {
        let negative = self.bool()?;
        let value = self.bits(11)? as f32 / 2047.0;
        Ok(if negative { -value } else { value })
    }

    /// Reads a unit vector. z is not sent, only its sign.
    pub fn normal_vec3(&mut self) -> Result<[f32; 3]> {
        let has_x = self.bool()?;
        let has_y = self.bool()?;
        let x = if has_x { self.normal()? } else { 0.0 };
        let y = if has_y { self.normal()? } else { 0.0 };
        let z_negative = self.bool()?;
        let z = (1.0 - x * x - y * y).max(0.0).sqrt();
        Ok([x, y, if z_negative { -z } else { z }])
    }

    /// Reads bytes up to a zero byte.
    pub fn c_string(&mut self) -> Result<Vec<u8>> {
        let mut out = Vec::new();
        loop {
            match self.bits(8)? as u8 {
                0 => return Ok(out),
                _ if out.len() >= MAX_STRING => {
                    return Err(ParseError::TooLarge("string", out.len() as u64))
                }
                byte => out.push(byte),
            }
        }
    }

    /// Reads whole bytes, which can start in the middle of a byte.
    pub fn bytes(&mut self, count: usize) -> Result<Vec<u8>> {
        // Checking first means a bad size can't make me allocate much.
        if count > self.bits_left() / 8 {
            return Err(ParseError::BitOverrun);
        }
        let mut out = Vec::with_capacity(count);
        self.append_bytes(count, &mut out)?;
        Ok(out)
    }

    /// Same as `bytes`, but adds to a buffer that the caller can reuse.
    pub fn append_bytes(&mut self, count: usize, out: &mut Vec<u8>) -> Result<()> {
        if count > self.bits_left() / 8 {
            return Err(ParseError::BitOverrun);
        }
        if self.pos % 8 == 0 {
            let start = self.pos / 8;
            out.extend_from_slice(&self.data[start..start + count]);
            self.pos += count * 8;
            return Ok(());
        }
        let mut left = count;
        while left >= 4 {
            out.extend_from_slice(&self.bits(32)?.to_le_bytes());
            left -= 4;
        }
        for _ in 0..left {
            out.push(self.bits(8)? as u8);
        }
        Ok(())
    }

    /// Reads `count` bits into bytes. The last byte is padded with zeros.
    pub fn bits_to_bytes(&mut self, count: usize) -> Result<Vec<u8>> {
        let mut out = self.bytes(count / 8)?;
        if count % 8 != 0 {
            out.push(self.bits((count % 8) as u32)? as u8);
        }
        Ok(out)
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    /// Turns a string like "1 0110" into bytes, first character = first bit.
    fn stream(bits: &str) -> Vec<u8> {
        let mut out = Vec::new();
        for (i, c) in bits.chars().filter(|c| !c.is_whitespace()).enumerate() {
            if i % 8 == 0 {
                out.push(0);
            }
            if c == '1' {
                *out.last_mut().unwrap() |= 1 << (i % 8);
            }
        }
        out
    }

    #[test]
    fn reads_low_bits_first() {
        let mut r = BitReader::new(&[0b1010_0110, 0xFF]);
        assert_eq!(r.bits(3).unwrap(), 0b110);
        assert_eq!(r.bits(5).unwrap(), 0b10100);
        assert_eq!(r.bits(8).unwrap(), 0xFF);
        assert!(matches!(r.bits(1), Err(ParseError::BitOverrun)));
    }

    #[test]
    fn reads_32_bits_at_every_offset() {
        let data: Vec<u8> = (0..16).map(|i| i * 17).collect();
        let all = u128::from_le_bytes(data.clone().try_into().unwrap());
        for offset in 0..96 {
            let mut r = BitReader::new(&data);
            r.skip(offset).unwrap();
            assert_eq!(r.bits(32).unwrap(), (all >> offset) as u32);
        }
    }

    #[test]
    fn varints() {
        let mut r = BitReader::new(&[0x01, 0xAC, 0x02, 0x03, 0x04]);
        assert_eq!(r.varint().unwrap(), 1);
        assert_eq!(r.varint().unwrap(), 300);
        assert_eq!(r.signed_varint().unwrap(), -2);
        assert_eq!(r.signed_varint().unwrap(), 2);
        assert!(BitReader::new(&[0xFF; 20]).varint().is_err());
    }

    #[test]
    fn ubitvar_widths() {
        assert_eq!(BitReader::new(&stream("1010 00")).ubitvar().unwrap(), 5);
        assert_eq!(
            BitReader::new(&stream("1010 10 1000")).ubitvar().unwrap(),
            5 | 1 << 4
        );
        assert_eq!(
            BitReader::new(&stream("1010 01 00000001"))
                .ubitvar()
                .unwrap(),
            5 | 128 << 4
        );
    }

    #[test]
    fn coord_values() {
        assert_eq!(BitReader::new(&stream("00")).coord().unwrap(), 0.0);
        // Integer and fraction, negative, integer 0 means 1, fraction 16/32.
        let s = format!("11 1 {} 00001", "0".repeat(14));
        assert_eq!(BitReader::new(&stream(&s)).coord().unwrap(), -1.5);
    }

    #[test]
    fn unaligned_bytes_match_aligned_bytes() {
        let bits: String = "1".to_string() + &"01100101".repeat(7) + "0000000";
        let data = stream(&bits);
        let mut r = BitReader::new(&data);
        r.bits(1).unwrap();
        assert_eq!(r.bytes(7).unwrap(), vec![0b1010_0110; 7]);
    }

    #[test]
    fn huge_byte_count_is_an_error() {
        assert!(BitReader::new(&[1, 2, 3]).bytes(usize::MAX / 16).is_err());
    }
}
