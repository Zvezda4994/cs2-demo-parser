//! The error type for the whole parser.

use thiserror::Error;

pub type Result<T> = std::result::Result<T, ParseError>;

#[derive(Debug, Error)]
pub enum ParseError {
    #[error("not a CS2 demo: the file does not start with PBDEMS2")]
    BadMagic,
    #[error("the file ends in the middle of {0}")]
    UnexpectedEof(&'static str),
    #[error("tried to read past the end of a bit stream")]
    BitOverrun,
    #[error("{0} is too large: {1}")]
    TooLarge(&'static str, u64),
    #[error("could not decompress {0}")]
    Snappy(&'static str, #[source] snap::Error),
    #[error("could not decode the protobuf message {0}")]
    Protobuf(&'static str, #[source] prost::DecodeError),
    #[error("malformed {0}: {1}")]
    Malformed(&'static str, String),
    #[error("at tick {tick}: {source}")]
    AtTick {
        tick: i32,
        #[source]
        source: Box<ParseError>,
    },
}

impl ParseError {
    pub fn malformed(what: &'static str, detail: impl Into<String>) -> Self {
        ParseError::Malformed(what, detail.into())
    }

    /// Adds the tick to an error, unless it already has one.
    pub fn at_tick(self, tick: i32) -> Self {
        match self {
            e @ ParseError::AtTick { .. } => e,
            e => ParseError::AtTick {
                tick,
                source: Box::new(e),
            },
        }
    }
}
