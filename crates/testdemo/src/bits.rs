//! The opposite of the parser's `BitReader`.

#[derive(Default, Clone)]
pub struct BitWriter {
    bytes: Vec<u8>,
    /// Bits used in the last byte, 0 if it is full.
    used: u32,
}

impl BitWriter {
    pub fn finish(self) -> Vec<u8> {
        self.bytes
    }

    pub fn bits(&mut self, value: u64, count: u32) {
        for i in 0..count {
            if self.used == 0 {
                self.bytes.push(0);
            }
            if let Some(last) = self.bytes.last_mut() {
                *last |= ((value >> i & 1) as u8) << self.used;
            }
            self.used = (self.used + 1) % 8;
        }
    }

    pub fn bool(&mut self, value: bool) {
        self.bits(value.into(), 1);
    }

    /// Bits written as text, first bit first.
    pub fn code(&mut self, code: &str) {
        for c in code.chars() {
            self.bool(c == '1');
        }
    }

    pub fn varint(&mut self, mut value: u64) {
        while value >= 0x80 {
            self.bits(value & 0x7F | 0x80, 8);
            value >>= 7;
        }
        self.bits(value, 8);
    }

    pub fn signed_varint(&mut self, value: i64) {
        self.varint((value << 1 ^ value >> 63) as u64);
    }

    pub fn ubitvar(&mut self, value: u32) {
        let (kind, extra) = match value {
            0..=0xF => (0, 0),
            0x10..=0xFF => (1, 4),
            0x100..=0xFFF => (2, 8),
            _ => (3, 28),
        };
        self.bits((value & 0xF | kind << 4).into(), 6);
        self.bits((value >> 4).into(), extra);
    }

    /// The variant for field paths.
    pub fn ubitvar_fp(&mut self, value: u32) {
        for width in [2, 4, 10, 17] {
            let fits = value < 1 << width;
            self.bool(fits);
            if fits {
                return self.bits(value.into(), width);
            }
        }
        self.bits(value.into(), 31);
    }

    pub fn bytes(&mut self, bytes: &[u8]) {
        for &b in bytes {
            self.bits(b.into(), 8);
        }
    }

    pub fn string(&mut self, s: &str) {
        self.bytes(s.as_bytes());
        self.bits(0, 8);
    }
}
