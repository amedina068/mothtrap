//! The codec of `events.payload`: the normalized event as JSON, compressed with gzip. The Rust
//! ingest writes the column with the same format. `docs/event-model.md` describes the JSON.

use std::io::{Read, Write};

use flate2::Compression;
use flate2::read::GzDecoder;
use flate2::write::GzEncoder;
use serde_json::{Map, Value};

#[derive(Debug, thiserror::Error)]
pub enum PayloadError {
    #[error("The event payload is not gzip data.")]
    NotGzip,
    #[error("The event payload is not valid gzip data.")]
    BadGzip,
    #[error("The event payload is not valid JSON.")]
    BadJson,
    #[error("The event payload is not a JSON object.")]
    NotAnObject,
}

/// The event from the bytes of `events.payload`.
pub fn decode(bytes: &[u8]) -> Result<Map<String, Value>, PayloadError> {
    if !bytes.starts_with(&[0x1f, 0x8b]) {
        return Err(PayloadError::NotGzip);
    }

    let mut json = Vec::new();
    GzDecoder::new(bytes)
        .read_to_end(&mut json)
        .map_err(|_| PayloadError::BadGzip)?;

    match serde_json::from_slice::<Value>(&json).map_err(|_| PayloadError::BadJson)? {
        Value::Object(event) => Ok(event),
        _ => Err(PayloadError::NotAnObject),
    }
}

/// The bytes to write into `events.payload`, with gzip level 6 as the ingest writes them.
pub fn encode(event: &Value) -> Vec<u8> {
    let mut encoder = GzEncoder::new(Vec::new(), Compression::new(6));
    encoder
        .write_all(json(event).as_bytes())
        .expect("writing to memory succeeds");
    encoder.finish().expect("writing to memory succeeds")
}

/// The JSON text of the event, before compression. `events.payload_size` is its length in bytes.
pub fn json(event: &Value) -> String {
    serde_json::to_string(event).expect("a JSON value always serializes")
}
