//! The codec of `events.payload`: the normalized event as JSON, compressed with gzip. The Rust
//! ingest writes the column with the same format. `docs/event-model.md` describes the JSON.

use std::io::{Read, Write};

use flate2::Compression;
use flate2::read::GzDecoder;
use flate2::write::GzEncoder;
use ingest_core::client::{self, Client};
use ingest_core::limits::MAX_TAGS;
use ingest_core::normalize::mothtrap::{SERVER_CONTEXT, VALUES_OMITTED};
use ingest_core::values::{self, NOTE_KEY, note, note_count};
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

/// The event from the bytes of `events.payload`, with at most [`values::MAX_VALUES`] values of free
/// data.
pub fn decode(bytes: &[u8]) -> Result<Map<String, Value>, PayloadError> {
    decode_with_omitted(bytes).map(|(event, _)| event)
}

/// [`decode`], and the number of values of the SDK that the event does not have. The number is 0 for
/// an event with at most [`values::MAX_VALUES`] values of free data. In a larger event, a list or an
/// object that lost items has a note with their number. The ingest removes the other values
/// (`contexts.mothtrap.values_omitted`), and this read removes them from an event that the server
/// stored before that limit. The stored event does not change.
pub fn decode_with_omitted(bytes: &[u8]) -> Result<(Map<String, Value>, usize), PayloadError> {
    if !bytes.starts_with(&[0x1f, 0x8b]) {
        return Err(PayloadError::NotGzip);
    }

    let mut json = Vec::new();
    GzDecoder::new(bytes)
        .read_to_end(&mut json)
        .map_err(|_| PayloadError::BadGzip)?;

    match values::read(&json).map_err(|_| PayloadError::BadJson)? {
        (Value::Object(mut event), omitted) => {
            let more_tags = event.get_mut("tags").map_or(0, cap_tags);
            let not_stored = not_stored(&event);
            Ok((event, omitted + more_tags + not_stored))
        }
        _ => Err(PayloadError::NotAnObject),
    }
}

/// The number of values that the ingest removed from the event.
fn not_stored(event: &Map<String, Value>) -> usize {
    let facts = event.get("contexts").and_then(|contexts| contexts.get(SERVER_CONTEXT));
    let omitted = facts
        .and_then(|facts| facts.get(VALUES_OMITTED))
        .and_then(Value::as_u64);
    omitted.and_then(|omitted| omitted.try_into().ok()).unwrap_or(0)
}

/// Keeps the first `MAX_TAGS` tags with a note, and returns the number of the other tags. An event
/// that the ingest stored before the limit can have thousands of tags.
fn cap_tags(tags: &mut Value) -> usize {
    let Some(tags) = tags.as_object_mut().filter(|tags| tags.len() > MAX_TAGS) else {
        return 0;
    };

    // `values::read` can have put its own note here, for the tags that it did not build.
    let not_built = tags
        .shift_remove(NOTE_KEY)
        .and_then(|note| note_count(note.as_str()?))
        .unwrap_or(0);
    let all = std::mem::take(tags);
    let more = all.len().saturating_sub(MAX_TAGS);
    *tags = all.into_iter().take(MAX_TAGS).collect();
    if more + not_built > 0 {
        tags.insert(NOTE_KEY.to_owned(), note(more + not_built));
    }

    more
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
    compress(&json(event))
}

/// [`encode`] for the text of [`json`], for a caller that also needs the size of the text.
pub fn compress(json: &str) -> Vec<u8> {
    let mut encoder = GzEncoder::new(Vec::new(), Compression::new(6));
    encoder.write_all(json.as_bytes()).expect("writing to memory succeeds");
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
    use ingest_core::values::MAX_VALUES;
    use serde_json::{Map, Value, json};

    use super::{decode, decode_with_omitted, encode, summary};

    fn values(value: &Value) -> usize {
        1 + match value {
            Value::Array(items) => items.iter().map(values).sum(),
            Value::Object(items) => items.values().map(values).sum(),
            _ => 0,
        }
    }

    /// An event with `extra.v` = the JSON value, and 250 frames and 100 breadcrumbs.
    fn large(value: &Value) -> Value {
        let frames: Vec<Value> = (0..250).map(|n| json!({ "function": format!("f{n}") })).collect();
        let breadcrumbs: Vec<Value> = (0..100).map(|n| json!({ "message": format!("m{n}") })).collect();

        json!({
            "exception": { "values": [{ "type": "E", "stacktrace": { "frames": frames } }] },
            "breadcrumbs": breadcrumbs,
            "extra": { "v": value, "after": "kept" },
            "sdk": { "name": "mothtrap.test" },
        })
    }

    /// Each shape of a large event of 1 MiB gives at most `MAX_VALUES` values and the notes. The
    /// frames, the breadcrumbs and the other sections stay.
    #[test]
    fn a_read_builds_a_bounded_number_of_values() {
        let shapes = [
            ("numbers", json!(vec![1; 400_000])),
            ("empty objects", json!(vec![json!({}); 250_000])),
            ("one-key objects", json!(vec![json!({ "": 1 }); 100_000])),
            ("lists of one", json!(vec![json!([1]); 200_000])),
            (
                "many keys",
                Value::Object((0..80_000).map(|n| (format!("k{n}"), json!(1))).collect()),
            ),
            // Many lists that are each under the first number of items.
            ("lists of lists", json!(vec![vec![1; 1_000]; 400])),
            (
                "deep lists",
                (0..9).fold(json!(1), |inner, _| {
                    json!([inner.clone(), inner.clone(), inner.clone(), inner])
                }),
            ),
        ];

        for (name, value) in shapes {
            let event = large(&value);
            let (read, omitted) = decode_with_omitted(&encode(&event)).expect("the event");
            let read = Value::Object(read);

            assert!(omitted > 0, "{name}");
            assert!(
                values(&read) <= MAX_VALUES + MAX_VALUES / 4,
                "{name}: {}",
                values(&read)
            );
            assert_eq!(read["exception"], event["exception"], "{name}");
            assert_eq!(read["breadcrumbs"], event["breadcrumbs"], "{name}");
            assert_eq!(read["extra"]["after"], "kept", "{name}");
            assert_eq!(read["sdk"], event["sdk"], "{name}");
        }
    }

    /// The limit counts values, not bytes, and only the free data. An event with long texts, with
    /// `MAX_VALUES` values of free data, or with each frame that the ingest permits, is complete.
    #[test]
    fn an_event_at_the_limit_is_complete() {
        // `extra`, `v`, `after`, `sdk` and `sdk.name` are 5 values of free data.
        let exact = large(&json!(vec![1; MAX_VALUES - 5]));
        let texts = large(&json!(vec!["t".repeat(1_000); 900]));
        let frame = json!({ "function": "f", "lineno": 1, "pre_context": ["a", "b", "c", "d", "e"] });
        let exception = json!({ "type": "E", "stacktrace": { "frames": vec![frame; 250] } });
        let frames = json!({ "exception": { "values": vec![exception; 10] } });

        for event in [exact, texts, frames] {
            let (read, omitted) = decode_with_omitted(&encode(&event)).expect("the event");

            assert_eq!(omitted, 0);
            assert_eq!(Value::Object(read), event);
        }

        let (_, omitted) = decode_with_omitted(&encode(&large(&json!(vec![1; MAX_VALUES - 4])))).expect("the event");
        assert!(omitted > 0);
    }

    /// The ingest removed 390,000 values, and the read removes none.
    #[test]
    fn a_read_tells_the_number_of_values_that_the_server_did_not_store() {
        let mut event = large(&json!(vec![1; 10_000]));
        event["contexts"] = json!({ "mothtrap": { "values_omitted": 390_000 } });

        let (_, omitted) = decode_with_omitted(&encode(&event)).expect("the event");

        assert_eq!(omitted, 390_000);
    }

    #[test]
    fn a_cut_list_and_a_cut_object_say_how_many_items_they_do_not_show() {
        let object: Map<String, Value> = (0..20_000).map(|n| (format!("k{n}"), json!(1))).collect();
        let event = json!({ "extra": { "list": vec![1; 60_000], "object": object } });

        let read = Value::Object(decode(&encode(&event)).expect("the event"));

        assert_eq!(read["extra"]["list"].as_array().map(Vec::len), Some(10_001));
        assert_eq!(read["extra"]["list"][10_000], "50000 more items are not shown");
        assert_eq!(read["extra"]["object"]["[not shown]"], "10000 more items are not shown");
        assert_eq!(read["extra"]["object"]["k9999"], 1);
    }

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
