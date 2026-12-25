//! The codec of `events.payload`: the normalized event as JSON, compressed with gzip. The Rust
//! ingest writes the column with the same format. `docs/event-model.md` describes the JSON.

use std::io::{Read, Write};

use flate2::Compression;
use flate2::read::GzDecoder;
use flate2::write::GzEncoder;
use ingest_core::client::{self, Client};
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

/// The columns of `events` with the names of the client. They are also the keys of `issue_clients`.
pub const CLIENT_KEYS: [&str; 3] = ["browser", "os", "device"];

/// The browser, the system and the device in the `User-Agent` header of the request of the event.
pub fn client(payload: &Map<String, Value>) -> Client {
    let headers = payload.get("request").and_then(|request| request.get("headers"));
    headers
        .and_then(Value::as_object)
        .and_then(|headers| headers.iter().find(|(name, _)| name.eq_ignore_ascii_case("user-agent")))
        .and_then(|(_, value)| value.as_str())
        .map(client::parse)
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use serde_json::{Map, Value, json};

    use super::summary;

    fn event(value: Value) -> Map<String, Value> {
        match value {
            Value::Object(map) => map,
            _ => Map::new(),
        }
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

    /// The tests of the codec on the shared fixtures. They moved here from
    /// `crates/ingest-core`, which had a second codec that nothing used.
    mod fixtures {
        use std::fs;
        use std::path::{Path, PathBuf};

        use ingest_core::model::Event;
        use serde_json::Value;

        use super::super::{PayloadError, decode, encode, json};

        fn fixtures(folder: &str) -> PathBuf {
            Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("tests/fixtures")
                .join(folder)
        }

        fn events() -> Vec<(String, Value)> {
            let mut events: Vec<(String, Value)> = fs::read_dir(fixtures("events"))
                .unwrap()
                .map(|entry| entry.unwrap().path())
                .filter(|path| path.extension().is_some_and(|ext| ext == "json"))
                .map(|path| {
                    let name = path.file_name().unwrap().to_string_lossy().into_owned();
                    (name, serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap())
                })
                .collect();
            events.sort_by(|a, b| a.0.cmp(&b.0));
            events
        }

        fn message_only() -> Event {
            serde_json::from_str(&fs::read_to_string(fixtures("events").join("message-only.json")).unwrap()).unwrap()
        }

        fn decode_event(bytes: &[u8]) -> Event {
            serde_json::from_value(Value::Object(decode(bytes).unwrap())).unwrap()
        }

        #[test]
        fn each_fixture_survives_the_codec() {
            let events = events();
            assert!(events.len() >= 8);
            for (name, event) in events {
                let bytes = encode(&event);
                assert_eq!(bytes.get(..2), Some(&[0x1f, 0x8b][..]), "{name} is not gzip");
                assert_eq!(Value::Object(decode(&bytes).unwrap()), event, "{name}");
                // `events.payload_size` is the size of the JSON before compression.
                assert_eq!(json(&event).len(), serde_json::to_vec(&event).unwrap().len(), "{name}");
            }
        }

        #[test]
        fn decode_reads_the_payload_that_php_wrote() {
            let bytes = fs::read(fixtures("payload").join("message-only.v0.2.0.json.gz")).unwrap();
            assert_eq!(decode_event(&bytes), message_only());
        }

        #[test]
        fn the_committed_rust_payload_is_current() {
            let bytes = fs::read(fixtures("payload").join("message-only.rust.json.gz")).unwrap();
            assert_eq!(decode_event(&bytes), message_only());
        }

        /// Writes `tests/fixtures/payload/message-only.rust.json.gz`. Run it with
        /// `cargo test --lib -- --ignored write_the_rust_golden_payload` after a change to the codec.
        #[test]
        #[ignore = "it writes the golden payload"]
        fn write_the_rust_golden_payload() {
            let event = serde_json::to_value(message_only()).unwrap();
            fs::write(fixtures("payload").join("message-only.rust.json.gz"), encode(&event)).unwrap();
        }

        #[test]
        fn decode_refuses_bytes_that_are_not_gzip() {
            assert!(matches!(
                decode(br#"{"event_id": "not compressed"}"#),
                Err(PayloadError::NotGzip)
            ));
        }
    }
}
