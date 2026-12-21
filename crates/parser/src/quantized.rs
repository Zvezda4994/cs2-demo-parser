//! Floats that are sent as a small integer over a known range.
//!
//! A field says "low, high, bit count, flags". The value is then
//! `low + fraction * (high - low)`. The flags exist because some exact values
//! matter: a plain 8 bit value over -1..1 can't hit 0, for example. With a flag
//! set, one extra bit is sent first that means "it is exactly that value". Both
//! sides have to agree on which flags are active, or all later bits are read
//! from the wrong place.

use crate::bits::BitReader;
use crate::error::Result;

const ROUND_DOWN: u32 = 1;
const ROUND_UP: u32 = 2;
const ENCODE_ZERO: u32 = 4;
const ENCODE_INTEGERS: u32 = 8;

#[derive(Debug, Clone, PartialEq)]
pub struct QuantizedFloat {
    low: f32,
    high: f32,
    bits: u32,
    flags: u32,
    /// Turns a value offset into steps. Only used to work out the flags.
    encode_scale: f32,
    /// Turns the integer into a fraction of the range.
    decode_scale: f32,
}

impl QuantizedFloat {
    /// `bits` has to be 1 to 31. With 0 or 32 bits the field is a plain float
    /// and the caller does not get here.
    pub fn new(bits: u32, flags: u32, low: f32, high: f32) -> Self {
        let mut q = QuantizedFloat {
            low,
            high,
            bits: bits.clamp(1, 31),
            flags: normalize_flags(flags, low, high),
            encode_scale: 0.0,
            decode_scale: 0.0,
        };
        let mut steps = (1u64 << q.bits) as f32;

        // Rounding down means the top value is never sent, so the range gets one
        // step shorter at the top. Rounding up does the same at the bottom.
        if q.flags & ROUND_DOWN != 0 {
            q.high -= (q.high - q.low) / steps;
        } else if q.flags & ROUND_UP != 0 {
            q.low += (q.high - q.low) / steps;
        }

        if q.flags & ENCODE_INTEGERS != 0 {
            // Every integer in the range must be hit exactly, so the range grows
            // to a power of two and the bit count grows until it fits.
            let delta = (q.high - q.low).clamp(1.0, (1u32 << 30) as f32);
            let range_log2 = delta.log2().ceil() as u32;
            let range = (1u64 << range_log2) as f32;
            q.bits = q.bits.max(range_log2 + 1).min(31);
            steps = (1u64 << q.bits) as f32;
            q.high = q.low + range - range / steps;
        }

        q.encode_scale = encode_scale(q.bits, q.high - q.low);
        q.decode_scale = 1.0 / (steps - 1.0);

        // If the normal encoding already hits the special value, the extra bit
        // is not sent.
        if q.flags & ROUND_DOWN != 0 && q.round_trip(q.low) == q.low {
            q.flags &= !ROUND_DOWN;
        }
        if q.flags & ROUND_UP != 0 && q.round_trip(q.high) == q.high {
            q.flags &= !ROUND_UP;
        }
        if q.flags & ENCODE_ZERO != 0 && q.round_trip(0.0) == 0.0 {
            q.flags &= !ENCODE_ZERO;
        }
        q
    }

    /// Encodes a value and decodes it again.
    fn round_trip(&self, value: f32) -> f32 {
        if value <= self.low {
            return self.low;
        }
        if value >= self.high {
            return self.high;
        }
        let step = ((value - self.low) * self.encode_scale) as u32;
        self.low + (self.high - self.low) * (step as f32 * self.decode_scale)
    }

    pub fn decode(&self, r: &mut BitReader) -> Result<f32> {
        if self.flags & ROUND_DOWN != 0 && r.bool()? {
            return Ok(self.low);
        }
        if self.flags & ROUND_UP != 0 && r.bool()? {
            return Ok(self.high);
        }
        if self.flags & ENCODE_ZERO != 0 && r.bool()? {
            return Ok(0.0);
        }
        let step = r.bits(self.bits)?;
        Ok(self.low + (self.high - self.low) * (step as f32 * self.decode_scale))
    }
}

/// Drops flags that make no sense for the range.
fn normalize_flags(mut flags: u32, low: f32, high: f32) -> u32 {
    if flags & ENCODE_ZERO != 0 {
        // Zero is an end of the range: rounding towards that end is the same.
        if low == 0.0 {
            flags = (flags | ROUND_DOWN) & !ENCODE_ZERO;
        } else if high == 0.0 {
            flags = (flags | ROUND_UP) & !ENCODE_ZERO;
        } else if low > 0.0 || high < 0.0 {
            flags &= !ENCODE_ZERO;
        }
    }
    if flags & ENCODE_INTEGERS != 0 {
        flags &= !(ROUND_DOWN | ROUND_UP | ENCODE_ZERO);
    }
    flags
}

/// Steps per unit. Scaled down a little if float rounding would push the top of
/// the range past the largest integer that fits.
fn encode_scale(bits: u32, range: f32) -> f32 {
    let max_step = ((1u64 << bits) - 1) as f32;
    if range.abs() <= 0.0 {
        return max_step;
    }
    let scale = max_step / range;
    let fits = |s: f32| f64::from(s * range) <= f64::from(max_step);
    [1.0, 0.9999, 0.99, 0.9, 0.8, 0.7]
        .into_iter()
        .map(|factor| scale * factor)
        .find(|&s| fits(s))
        .unwrap_or(scale)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn covers_the_whole_range() {
        let q = QuantizedFloat::new(8, 0, -10.0, 10.0);
        assert_eq!(q.decode(&mut BitReader::new(&[0])).unwrap(), -10.0);
        assert_eq!(q.decode(&mut BitReader::new(&[255])).unwrap(), 10.0);
    }

    #[test]
    fn encode_zero_costs_one_bit_and_is_exact() {
        let q = QuantizedFloat::new(8, ENCODE_ZERO, -10.0, 10.0);
        let mut r = BitReader::new(&[0b1, 0]);
        assert_eq!(q.decode(&mut r).unwrap(), 0.0);
        assert_eq!(r.position(), 1);
        let mut r = BitReader::new(&[0, 0]);
        assert_eq!(q.decode(&mut r).unwrap(), -10.0);
        assert_eq!(r.position(), 9);
    }

    #[test]
    fn zero_at_the_low_end_needs_no_extra_bit() {
        let q = QuantizedFloat::new(10, ENCODE_ZERO, 0.0, 1024.0);
        let mut r = BitReader::new(&[0, 0]);
        assert_eq!(q.decode(&mut r).unwrap(), 0.0);
        assert_eq!(r.position(), 10);
        // Rounding down made the range one step shorter, so step n is n. Only up
        // to float rounding, which the format does not promise to avoid.
        let mut r = BitReader::new(&[100, 0]);
        assert!((q.decode(&mut r).unwrap() - 100.0).abs() < 1e-4);
    }

    #[test]
    fn integers_are_exact() {
        let q = QuantizedFloat::new(11, ENCODE_INTEGERS, 0.0, 1024.0);
        let mut r = BitReader::new(&[0b0000_0110, 0]);
        assert_eq!(q.decode(&mut r).unwrap(), 3.0);
    }
}
