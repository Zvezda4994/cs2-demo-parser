//! The outer layer of the file: a header and then a list of frames.

use crate::error::{ParseError, Result};
use crate::proto::EDemoCommands;
use std::borrow::Cow;

const MAGIC: &[u8; 8] = b"PBDEMS2\0";
pub(crate) const HEADER_SIZE: usize = 16;
const COMPRESSED: u32 = EDemoCommands::DemIsCompressed as u32;

/// Limit for one decompressed frame. The biggest one in my demos has 165 KB.
/// Without a limit, a broken file could ask for 4 GB.
pub const MAX_DECOMPRESSED: usize = 16 << 20;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FileHeader {
    /// Where the FileInfo frame starts. Zero if the recording was cut off.
    pub file_info_offset: i32,
    pub spawn_groups_offset: i32,
}

#[derive(Debug, Clone, Copy)]
pub struct Frame<'a> {
    /// Offset of the frame in the file. Only used for error messages and stats.
    pub offset: usize,
    /// One of `EDemoCommands`, without the compressed bit.
    pub command: i32,
    /// -1 for everything that comes before the match.
    pub tick: i32,
    pub compressed: bool,
    raw: &'a [u8],
}

impl<'a> Frame<'a> {
    /// `DEM_Stop` is the last frame. What comes after it is only an index.
    pub(crate) fn is_stop(&self) -> bool {
        self.command == EDemoCommands::DemStop as i32
    }

    pub fn raw_len(&self) -> usize {
        self.raw.len()
    }

    /// The protobuf bytes, decompressed if needed.
    pub fn body(&self) -> Result<Cow<'a, [u8]>> {
        if self.compressed {
            Ok(Cow::Owned(decompress(self.raw, "a frame")?))
        } else {
            Ok(Cow::Borrowed(self.raw))
        }
    }
}

/// Snappy decompression that checks the claimed size before allocating.
pub fn decompress(data: &[u8], what: &'static str) -> Result<Vec<u8>> {
    let size = snap::raw::decompress_len(data).map_err(|e| ParseError::Snappy(what, e))?;
    // Snappy can't do better than about 64 bytes out for 3 bytes in, so a claim
    // far above that is a lie.
    if size > MAX_DECOMPRESSED || size > data.len().saturating_mul(32).saturating_add(64) {
        return Err(ParseError::TooLarge(what, size as u64));
    }
    snap::raw::Decoder::new().decompress_vec(data).map_err(|e| ParseError::Snappy(what, e))
}

/// Limit for a frame as it is in the file. The biggest one in my demos is far under
/// 1 MB. `DemoStream` keeps a frame in memory until all of it is there, so without a
/// limit a broken size would make it collect the rest of the file.
pub const MAX_FRAME: usize = 16 << 20;

/// What is at the start of some bytes of a demo.
pub(crate) enum Parsed<'a> {
    /// A frame and how many bytes it takes up.
    Frame(Frame<'a>, usize),
    /// The bytes end in the middle of this.
    Incomplete(&'static str),
}

fn varint32(data: &[u8], pos: &mut usize) -> Result<Option<u32>> {
    let mut value = 0u32;
    for shift in (0..35).step_by(7) {
        let Some(&byte) = data.get(*pos) else { return Ok(None) };
        *pos += 1;
        value |= u32::from(byte & 0x7F) << shift;
        if byte & 0x80 == 0 {
            return Ok(Some(value));
        }
    }
    Err(ParseError::malformed("frame header", "varint longer than 5 bytes"))
}

/// Reads the frame that starts at the first byte. `offset` is only passed on.
pub(crate) fn parse_frame(data: &[u8], offset: usize) -> Result<Parsed<'_>> {
    let mut pos = 0;
    let mut numbers = [0u32; 3];
    for number in &mut numbers {
        match varint32(data, &mut pos)? {
            Some(value) => *number = value,
            None => return Ok(Parsed::Incomplete("a frame header")),
        }
    }
    let [command, tick, size] = numbers;
    let size = size as usize;
    if size > MAX_FRAME {
        return Err(ParseError::TooLarge("a frame", size as u64));
    }
    let Some(raw) = data.get(pos..pos + size) else {
        return Ok(Parsed::Incomplete("a frame"));
    };
    let frame = Frame {
        offset,
        command: (command & !COMPRESSED) as i32,
        tick: tick as i32,
        compressed: command & COMPRESSED != 0,
        raw,
    };
    Ok(Parsed::Frame(frame, pos + size))
}

/// Reads the header. The frames start after `HEADER_SIZE` bytes.
pub(crate) fn parse_header(data: &[u8]) -> Result<FileHeader> {
    if !data.starts_with(MAGIC) {
        return Err(ParseError::BadMagic);
    }
    if data.len() < HEADER_SIZE {
        return Err(ParseError::UnexpectedEof("the file header"));
    }
    let int = |at: usize| i32::from_le_bytes([data[at], data[at + 1], data[at + 2], data[at + 3]]);
    Ok(FileHeader { file_info_offset: int(8), spawn_groups_offset: int(12) })
}

/// Walks over the frames of a demo without decoding them.
pub struct FrameReader<'a> {
    data: &'a [u8],
    pos: usize,
    header: FileHeader,
    done: bool,
}

impl<'a> FrameReader<'a> {
    pub fn new(data: &'a [u8]) -> Result<Self> {
        Ok(FrameReader { data, pos: HEADER_SIZE, header: parse_header(data)?, done: false })
    }

    pub fn header(&self) -> FileHeader {
        self.header
    }
}

impl<'a> Iterator for FrameReader<'a> {
    type Item = Result<Frame<'a>>;

    /// Stops at `DEM_Stop`, at the end of the file, or after the first error.
    fn next(&mut self) -> Option<Self::Item> {
        let data = self.data.get(self.pos..).filter(|d| !self.done && !d.is_empty())?;
        let frame = match parse_frame(data, self.pos) {
            Ok(Parsed::Frame(frame, used)) => {
                self.pos += used;
                self.done = frame.is_stop();
                return Some(Ok(frame));
            }
            Ok(Parsed::Incomplete(what)) => Err(ParseError::UnexpectedEof(what)),
            Err(e) => Err(e),
        };
        self.done = true;
        Some(frame)
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn file(frames: &[u8]) -> Vec<u8> {
        let mut data = MAGIC.to_vec();
        data.extend_from_slice(&100i32.to_le_bytes());
        data.extend_from_slice(&50i32.to_le_bytes());
        data.extend_from_slice(frames);
        data
    }

    #[test]
    fn reads_header_and_plain_frame() {
        let data = file(&[7, 0x90, 0x01, 3, 9, 8, 7, 0, 5, 0]);
        let mut reader = FrameReader::new(&data).unwrap();
        assert_eq!(reader.header().file_info_offset, 100);
        let frame = reader.next().unwrap().unwrap();
        assert_eq!((frame.command, frame.tick, frame.compressed), (7, 144, false));
        assert_eq!(&*frame.body().unwrap(), &[9, 8, 7]);
        assert_eq!(reader.next().unwrap().unwrap().command, 0);
        assert!(reader.next().is_none());
    }

    #[test]
    fn reads_compressed_frame() {
        let body = vec![42u8; 500];
        let packed = snap::raw::Encoder::new().compress_vec(&body).unwrap();
        let mut frame = vec![7 | 64, 1, packed.len() as u8];
        frame.extend_from_slice(&packed);
        let data = file(&frame);
        let frame = FrameReader::new(&data).unwrap().next().unwrap().unwrap();
        assert!(frame.compressed);
        assert_eq!(&*frame.body().unwrap(), &body[..]);
    }

    #[test]
    fn tick_before_the_match_is_minus_one() {
        let data = file(&[7, 0xFF, 0xFF, 0xFF, 0xFF, 0x0F, 0]);
        assert_eq!(FrameReader::new(&data).unwrap().next().unwrap().unwrap().tick, -1);
    }

    #[test]
    fn rejects_other_files() {
        assert!(matches!(FrameReader::new(b"HL2DEMO\0aaaaaaaa"), Err(ParseError::BadMagic)));
        assert!(matches!(FrameReader::new(b""), Err(ParseError::BadMagic)));
        assert!(matches!(FrameReader::new(MAGIC), Err(ParseError::UnexpectedEof(_))));
    }

    #[test]
    fn cut_off_frame_is_an_error_and_then_the_end() {
        let data = file(&[7, 1, 100, 1, 2, 3]);
        let mut reader = FrameReader::new(&data).unwrap();
        assert!(reader.next().unwrap().is_err());
        assert!(reader.next().is_none());
    }

    #[test]
    fn lying_snappy_size_does_not_allocate() {
        // Claims 1 GB, has 3 bytes.
        let packed = [0x80, 0x80, 0x80, 0x80, 0x04, 0, 0, 0];
        assert!(matches!(decompress(&packed, "x"), Err(ParseError::TooLarge(..))));
    }
}
