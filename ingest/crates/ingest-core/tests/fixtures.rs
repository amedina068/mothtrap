//! The shared fixtures of the event model (`tests/fixtures` at the root of
//! the repository). Laravel reads the same files in
//! `tests/Feature/Contract/EventFixturesTest.php`.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "the test helpers stop the test on the first failure"
)]

use std::fs;
use std::path::{Path, PathBuf};

use ingest_core::limits;
use ingest_core::model::{Event, Level, Protocol};
use ingest_core::payload::{self, PayloadError};
use serde_json::Value;

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..")
}

fn fixtures(folder: &str) -> PathBuf {
    root().join("tests/fixtures").join(folder)
}

fn normalized_events() -> Vec<(String, Value)> {
    let mut events: Vec<(String, Value)> = fs::read_dir(fixtures("events"))
        .expect("read tests/fixtures/events")
        .map(|entry| entry.expect("a directory entry").path())
        .filter(|path| path.extension().is_some_and(|ext| ext == "json"))
        .map(|path| {
            let text = fs::read_to_string(&path).expect("read a fixture");
            let name = path.file_name().unwrap().to_string_lossy().into_owned();
            (
                name,
                serde_json::from_str(&text).expect("a fixture is JSON"),
            )
        })
        .collect();
    events.sort_by(|a, b| a.0.cmp(&b.0));
    events
}

fn message_only() -> Value {
    let text = fs::read_to_string(fixtures("events").join("message-only.json")).unwrap();
    serde_json::from_str(&text).unwrap()
}

#[test]
fn there_are_at_least_eight_normalized_events() {
    assert!(normalized_events().len() >= 8);
}

#[test]
fn each_fixture_deserializes_and_serializes_to_the_same_json() {
    for (name, json) in normalized_events() {
        let event: Event = serde_json::from_value(json.clone())
            .unwrap_or_else(|error| panic!("{name} does not match the model: {error}"));
        let again = serde_json::to_value(&event).expect("serialize the event");

        assert_eq!(json, again, "{name} changed after a round trip");
    }
}

#[test]
fn each_fixture_survives_the_payload_codec() {
    for (name, json) in normalized_events() {
        let event: Event = serde_json::from_value(json).unwrap();
        let encoded = payload::encode(&event).expect("encode");

        assert_eq!(&encoded.bytes[..2], &[0x1f, 0x8b], "{name} is not gzip");
        assert_eq!(
            encoded.json_size,
            serde_json::to_vec(&event).unwrap().len(),
            "{name}: json_size is the size of the JSON before compression"
        );
        assert_eq!(
            payload::decode(&encoded.bytes).expect("decode"),
            event,
            "{name}"
        );
    }
}

#[test]
fn the_model_refuses_an_unknown_key() {
    let mut json = message_only();
    json["title"] = Value::from("Not a field of the model");

    assert!(serde_json::from_value::<Event>(json).is_err());
}

#[test]
fn the_model_reads_the_typed_fields() {
    let event: Event = serde_json::from_value(message_only()).unwrap();

    assert_eq!(event.level, Level::Warning);
    assert_eq!(event.source.protocol, Protocol::Sentry);
    assert_eq!(
        event.message.unwrap().formatted,
        "Retrying charge 3 of 5 for order 1042"
    );
}

#[test]
fn decode_reads_the_payload_that_php_wrote() {
    let bytes = fs::read(fixtures("payload").join("message-only.php.json.gz")).unwrap();
    let expected: Event = serde_json::from_value(message_only()).unwrap();

    assert_eq!(
        payload::decode(&bytes).expect("decode the PHP payload"),
        expected
    );
}

#[test]
fn the_committed_rust_payload_is_current() {
    let bytes = fs::read(fixtures("payload").join("message-only.rust.json.gz")).unwrap();
    let expected: Event = serde_json::from_value(message_only()).unwrap();

    assert_eq!(
        payload::decode(&bytes).expect("decode the Rust payload"),
        expected
    );
}

/// Writes `tests/fixtures/payload/message-only.rust.json.gz`. The PHP test
/// `EventPayloadTest` decodes this file. Run it with
/// `cargo test -- --ignored write_the_rust_golden_payload` after a change to
/// the codec.
#[test]
#[ignore]
fn write_the_rust_golden_payload() {
    let event: Event = serde_json::from_value(message_only()).unwrap();
    let encoded = payload::encode(&event).unwrap();
    fs::write(
        fixtures("payload").join("message-only.rust.json.gz"),
        encoded.bytes,
    )
    .unwrap();
}

#[test]
fn decode_refuses_bytes_that_are_not_gzip() {
    assert!(matches!(
        payload::decode(br#"{"event_id": "not compressed"}"#),
        Err(PayloadError::NotGzip)
    ));
}

#[test]
fn the_limits_match_the_json_schema() {
    let text = fs::read_to_string(root().join("docs/event-model.schema.json")).unwrap();
    let schema: Value = serde_json::from_str(&text).unwrap();
    let defs = &schema["$defs"];
    let max = |value: &Value| usize::try_from(value.as_u64().expect("a number")).unwrap();

    assert_eq!(
        max(&schema["properties"]["exception"]["properties"]["values"]["maxItems"]),
        limits::MAX_EXCEPTIONS
    );
    assert_eq!(
        max(&defs["stacktrace"]["properties"]["frames"]["maxItems"]),
        limits::MAX_FRAMES
    );
    assert_eq!(
        max(&schema["properties"]["breadcrumbs"]["maxItems"]),
        limits::MAX_BREADCRUMBS
    );
    assert_eq!(
        max(&defs["frame"]["properties"]["pre_context"]["maxItems"]),
        limits::MAX_CONTEXT_LINES
    );
    assert_eq!(
        max(&defs["contextLine"]["maxLength"]),
        limits::MAX_CONTEXT_LINE_CHARS
    );
    assert_eq!(
        max(&defs["message"]["properties"]["formatted"]["maxLength"]),
        limits::MAX_MESSAGE_CHARS
    );
    assert_eq!(
        max(&defs["exceptionValue"]["properties"]["value"]["maxLength"]),
        limits::MAX_MESSAGE_CHARS
    );
    assert_eq!(
        max(&schema["properties"]["tags"]["propertyNames"]["maxLength"]),
        limits::MAX_TAG_KEY_CHARS
    );
    assert_eq!(
        max(&schema["properties"]["tags"]["additionalProperties"]["maxLength"]),
        limits::MAX_TAG_VALUE_CHARS
    );
    assert_eq!(
        max(&schema["properties"]["release"]["maxLength"]),
        limits::MAX_RELEASE_CHARS
    );
    assert_eq!(
        max(&schema["properties"]["environment"]["maxLength"]),
        limits::MAX_ENVIRONMENT_CHARS
    );
}
