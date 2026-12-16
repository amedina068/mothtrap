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

/// `message.formatted` of the event: the log message after the parameters are put in.
pub fn formatted_message(event: &Map<String, Value>) -> Option<&Value> {
    event.get("message").and_then(|message| message.get("formatted"))
}

/// The one-line text of the event: `Type: value` of the exception that the app raised last, with
/// no empty part, or else the log message. The MCP `list-events` tool shows it.
pub fn summary(event: &Map<String, Value>) -> Option<String> {
    let exceptions = event
        .get("exception")
        .and_then(|exception| exception.get("values"))
        .and_then(Value::as_array);

    if let Some(last) = exceptions.and_then(|values| values.last()) {
        let text = |key: &str| last.get(key).and_then(Value::as_str).unwrap_or_default().to_owned();
        let joined = format!("{}: {}", text("type"), text("value"));
        let trimmed = joined.trim_matches([':', ' ']);

        return (!trimmed.is_empty()).then(|| trimmed.to_owned());
    }

    formatted_message(event).and_then(Value::as_str).map(str::to_owned)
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

#[cfg(test)]
mod tests {
    use serde_json::{Map, Value, json};

    use super::summary;

    fn event(value: Value) -> Map<String, Value> {
        value.as_object().cloned().unwrap_or_default()
    }

    #[test]
    fn the_summary_is_the_last_exception_or_the_message() {
        let chained = event(json!({"exception": {"values": [
            {"type": "PDOException", "value": "gone away"},
            {"type": "QueryException", "value": "SQLSTATE[HY000]"},
        ]}}));
        assert_eq!(summary(&chained).as_deref(), Some("QueryException: SQLSTATE[HY000]"));

        let no_value = event(json!({"exception": {"values": [{"type": "TypeError"}]}}));
        assert_eq!(summary(&no_value).as_deref(), Some("TypeError"));

        let empty = event(json!({"exception": {"values": [{}]}, "message": {"formatted": "x"}}));
        assert_eq!(summary(&empty), None);

        let log = event(json!({"message": {"formatted": "Disk is 91% full"}}));
        assert_eq!(summary(&log).as_deref(), Some("Disk is 91% full"));
        assert_eq!(summary(&Map::new()), None);
    }
}
