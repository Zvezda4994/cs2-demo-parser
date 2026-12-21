//! Game events such as `player_death`.
//!
//! The server first sends a list that describes every event type. After that an
//! event is only an id and a list of values without names.

use crate::error::{ParseError, Result};
use crate::proto::c_msg_source1_legacy_game_event_list::DescriptorT;
use crate::proto::{csvc_msg_game_event::KeyT, CsvcMsgGameEvent};
use std::collections::HashMap;
use std::sync::Arc;

#[derive(Debug)]
pub struct EventType {
    pub name: String,
    pub keys: Vec<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum EventValue {
    Str(String),
    Float(f32),
    Int(i64),
    U64(u64),
    Bool(bool),
    /// The slot of a player. Use `GameEvent::player` to read it.
    Player(i32),
}

#[derive(Debug, Clone)]
pub struct GameEvent {
    pub tick: i32,
    pub kind: Arc<EventType>,
    pub values: Vec<EventValue>,
}

impl GameEvent {
    pub fn name(&self) -> &str {
        &self.kind.name
    }

    pub fn get(&self, key: &str) -> Option<&EventValue> {
        let at = self.kind.keys.iter().position(|k| k == key)?;
        self.values.get(at)
    }

    pub fn int(&self, key: &str) -> Option<i64> {
        match self.get(key)? {
            EventValue::Int(v) => Some(*v),
            EventValue::U64(v) => Some(*v as i64),
            EventValue::Bool(v) => Some(i64::from(*v)),
            EventValue::Player(v) => Some(i64::from(*v)),
            _ => None,
        }
    }

    pub fn float(&self, key: &str) -> Option<f32> {
        match self.get(key)? {
            EventValue::Float(v) => Some(*v),
            _ => None,
        }
    }

    pub fn str(&self, key: &str) -> Option<&str> {
        match self.get(key)? {
            EventValue::Str(v) => Some(v),
            _ => None,
        }
    }

    /// The player slot, or None if nobody is meant (falling damage, for example).
    pub fn player(&self, key: &str) -> Option<usize> {
        match self.get(key)? {
            EventValue::Player(v) => player_slot(*v),
            _ => None,
        }
    }

    /// True only if the key exists and is true.
    pub fn flag(&self, key: &str) -> bool {
        self.int(key).unwrap_or(0) != 0
    }
}

#[derive(Debug, Default)]
pub struct EventTypes {
    by_id: HashMap<i32, Arc<EventType>>,
}

impl EventTypes {
    pub fn set(&mut self, descriptors: Vec<DescriptorT>) {
        self.by_id = descriptors
            .into_iter()
            .map(|d| {
                let kind = EventType {
                    name: d.name().to_string(),
                    keys: d.keys.iter().map(|k| k.name().to_string()).collect(),
                };
                (d.eventid(), Arc::new(kind))
            })
            .collect();
    }

    pub fn decode(&self, msg: CsvcMsgGameEvent, tick: i32) -> Result<GameEvent> {
        let kind = self.by_id.get(&msg.eventid()).ok_or_else(|| {
            ParseError::malformed("game event", format!("unknown event id {}", msg.eventid()))
        })?;
        Ok(GameEvent {
            tick,
            kind: Arc::clone(kind),
            values: msg.keys.into_iter().map(value).collect(),
        })
    }
}

/// "Nobody" is sent as -1 or as 65535, depending on the event.
fn player_slot(raw: i32) -> Option<usize> {
    let slot = raw & 0xFFFF;
    (slot < 64).then_some(slot as usize)
}

fn value(key: KeyT) -> EventValue {
    match key.r#type() {
        1 => EventValue::Str(String::from_utf8_lossy(key.val_string()).into_owned()),
        2 => EventValue::Float(key.val_float()),
        4 => EventValue::Int(key.val_short().into()),
        9 => EventValue::Player(key.val_short()),
        5 => EventValue::Int(key.val_byte().into()),
        6 => EventValue::Bool(key.val_bool()),
        7 => EventValue::U64(key.val_uint64()),
        // 3 is a long and 8 is an entity handle stored as a long.
        _ => EventValue::Int(key.val_long().into()),
    }
}
