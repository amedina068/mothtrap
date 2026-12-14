//! The codec of `events.payload`: the normalized event as JSON, compressed
//! with gzip. Laravel reads the column with `App\Support\EventPayload`.

use std::io::{Read, Write};

use flate2::Compression;
use flate2::read::GzDecoder;
use flate2::write::GzEncoder;

use crate::model::Event;

/// The gzip level. Laravel uses the same level, but any level can decode.
const LEVEL: u32 = 6;

/// The first two bytes of a gzip stream.
const GZIP_MAGIC: [u8; 2] = [0x1f, 0x8b];

#[derive(Debug, thiserror::Error)]
pub enum PayloadError {
    #[error("the payload is not gzip data")]
    NotGzip,
    #[error("the gzip data is not valid: {0}")]
    Gzip(#[from] std::io::Error),
    #[error("the payload is not a valid event: {0}")]
    Json(#[from] serde_json::Error),
}

/// An encoded payload and the value of `events.payload_size`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Encoded {
    pub bytes: Vec<u8>,
    /// The size of the JSON before compression, in bytes.
    pub json_size: usize,
}

pub fn encode(event: &Event) -> Result<Encoded, PayloadError> {
    let json = serde_json::to_vec(event)?;
    let mut encoder = GzEncoder::new(Vec::with_capacity(json.len() / 4), Compression::new(LEVEL));
    encoder.write_all(&json)?;

    Ok(Encoded {
        bytes: encoder.finish()?,
        json_size: json.len(),
    })
}

pub fn decode(bytes: &[u8]) -> Result<Event, PayloadError> {
    if !bytes.starts_with(&GZIP_MAGIC) {
        return Err(PayloadError::NotGzip);
    }

    let mut json = Vec::new();
    GzDecoder::new(bytes).read_to_end(&mut json)?;

    Ok(serde_json::from_slice(&json)?)
}
