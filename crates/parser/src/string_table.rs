//! String tables: named lists of (key, bytes) that the server keeps in sync.

use crate::bits::BitReader;
use crate::error::{ParseError, Result};
use crate::frame::decompress;
use crate::proto::{CsvcMsgCreateStringTable, CsvcMsgUpdateStringTable};

/// How many earlier keys a new key can borrow its start from.
const HISTORY: usize = 32;
/// Limits against broken input. My demos have 12 tables with up to 69 entries.
const MAX_INDEX: usize = 1 << 15;
const MAX_TABLES: usize = 64;

const FLAG_VALUES_MAY_BE_COMPRESSED: i32 = 1;

#[derive(Debug, Clone, Default)]
pub struct Entry {
    pub key: String,
    pub value: Vec<u8>,
}

#[derive(Debug, Clone)]
pub struct StringTable {
    pub name: String,
    pub entries: Vec<Entry>,
    /// Set if every value has the same size: that size in bits.
    fixed_value_bits: Option<u32>,
    flags: i32,
    varint_sizes: bool,
}

#[derive(Debug, Default)]
pub struct StringTables {
    tables: Vec<StringTable>,
}

/// Which table changed and which of its entries.
#[derive(Debug)]
pub struct TableChange {
    pub table: usize,
    pub entries: Vec<usize>,
}

impl StringTables {
    pub fn get(&self, index: usize) -> Option<&StringTable> {
        self.tables.get(index)
    }

    pub fn by_name(&self, name: &str) -> Option<&StringTable> {
        self.tables.iter().find(|t| t.name == name)
    }

    pub fn clear(&mut self) {
        self.tables.clear();
    }

    pub fn create(&mut self, msg: CsvcMsgCreateStringTable) -> Result<TableChange> {
        if self.tables.len() >= MAX_TABLES {
            return Err(ParseError::TooLarge("number of string tables", self.tables.len() as u64));
        }
        let fixed_value_bits = if msg.user_data_fixed_size() {
            Some(msg.user_data_size_bits().max(0) as u32)
        } else {
            None
        };
        let mut table = StringTable {
            name: msg.name().to_string(),
            entries: Vec::new(),
            fixed_value_bits,
            flags: msg.flags(),
            varint_sizes: msg.using_varint_bitcounts(),
        };
        let count = msg.num_entries();
        let compressed = msg.data_compressed();
        let data = msg.string_data.unwrap_or_default();
        let data = if compressed { decompress(&data, "a string table")? } else { data };
        let entries = table.apply(&data, count)?;
        self.tables.push(table);
        Ok(TableChange { table: self.tables.len() - 1, entries })
    }

    pub fn update(&mut self, msg: &CsvcMsgUpdateStringTable) -> Result<TableChange> {
        let index = msg.table_id() as usize;
        let table = self.tables.get_mut(index).ok_or_else(|| {
            ParseError::malformed("string table update", format!("there is no table {index}"))
        })?;
        // The count is left out when only one entry changed.
        let count = msg.num_changed_entries.unwrap_or(1);
        let entries = table.apply(msg.string_data(), count)?;
        Ok(TableChange { table: index, entries })
    }
}

impl StringTable {
    /// Applies changes and returns the indexes of the changed entries.
    fn apply(&mut self, data: &[u8], count: i32) -> Result<Vec<usize>> {
        let mut r = BitReader::new(data);
        let mut changed = Vec::new();
        let mut history: Vec<Vec<u8>> = Vec::new();
        let mut next_index = 0usize;

        for _ in 0..count.max(0) {
            let index =
                if r.bool()? { next_index } else { next_index + 1 + r.varint32()? as usize };
            if index > MAX_INDEX {
                return Err(ParseError::TooLarge("string table index", index as u64));
            }
            next_index = index + 1;

            let key = if r.bool()? { Some(read_key(&mut r, &mut history)?) } else { None };
            let value = if r.bool()? { self.read_value(&mut r)? } else { Vec::new() };

            if index >= self.entries.len() {
                self.entries.resize_with(index + 1, Entry::default);
            }
            let entry = &mut self.entries[index];
            if let Some(key) = key {
                entry.key = String::from_utf8_lossy(&key).into_owned();
            }
            entry.value = value;
            changed.push(index);
        }
        Ok(changed)
    }

    fn read_value(&self, r: &mut BitReader) -> Result<Vec<u8>> {
        if let Some(bits) = self.fixed_value_bits {
            return r.bits_to_bytes(bits as usize);
        }
        let compressed = self.flags & FLAG_VALUES_MAY_BE_COMPRESSED != 0 && r.bool()?;
        let size = if self.varint_sizes { r.ubitvar()? } else { r.bits(17)? };
        let value = r.bytes(size as usize)?;
        if compressed {
            decompress(&value, "a string table value")
        } else {
            Ok(value)
        }
    }
}

/// A key is either sent whole, or as "the first n bytes of an earlier key" plus
/// the rest.
fn read_key(r: &mut BitReader, history: &mut Vec<Vec<u8>>) -> Result<Vec<u8>> {
    let mut key = Vec::new();
    if r.bool()? {
        let from = r.bits(5)? as usize;
        let len = r.bits(5)? as usize;
        if let Some(old) = history.get(from) {
            key.extend_from_slice(&old[..len.min(old.len())]);
        }
    }
    key.extend_from_slice(&r.c_string()?);
    if history.len() == HISTORY {
        history.remove(0);
    }
    history.push(key.clone());
    Ok(key)
}
