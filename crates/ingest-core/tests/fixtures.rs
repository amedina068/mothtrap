//! The shared fixtures of the event model (`tests/fixtures` at the root of
//! the repository). Laravel reads the same files in
//! `tests/Feature/Contract/EventFixturesTest.php` in v0.2.0. The codec
//! tests of `events.payload` are in `src/support/event_payload.rs`.

#![expect(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "the test helpers stop the test on the first failure"
)]

use std::assert_matches;
use std::fs;
use std::path::{Path, PathBuf};

use ingest_core::limits;
use ingest_core::model::{Event, Level, Protocol};
use serde_json::Value;

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn fixtures(folder: &str) -> PathBuf {
    root().join("tests/fixtures").join(folder)
}

fn normalized_events() -> Vec<(String, Value)> {
    let mut events: Vec<(String, Value)> = fs::read_dir(fixtures("events"))
        .expect("read tests/fixtures/events")
        .map(|entry| entry.expect("a directory entry").path())
        .filter(|path| path.extension().is_some_and(|ext| ext == "json"))
        // The `rustybar-` events have `source.protocol = "rustybar"`, and the
        // model gets `Protocol::Rustybar` in S3. Until then, `protocol_v1.rs`
        // checks them. S3 removes this filter.
        .filter(|path| {
            !path
                .file_name()
                .is_some_and(|name| name.to_string_lossy().starts_with("rustybar-"))
        })
        .map(|path| {
            let text = fs::read_to_string(&path).expect("read a fixture");
            let name = path.file_name().unwrap().to_string_lossy().into_owned();
            (name, serde_json::from_str(&text).expect("a fixture is JSON"))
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
fn the_model_refuses_an_unknown_key() {
    let mut json = message_only();
    json["title"] = Value::from("Not a field of the model");

    assert_matches!(serde_json::from_value::<Event>(json), Err(_));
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
    assert_eq!(max(&defs["contextLine"]["maxLength"]), limits::MAX_CONTEXT_LINE_CHARS);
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

    // The text limits of the normalization.
    let length = |path: &[&str]| {
        let mut node = &schema;
        for key in path {
            node = &node[*key];
        }
        max(&node["maxLength"])
    };
    let checks: [(&[&str], usize); 27] = [
        (&["properties", "logger"], limits::MAX_LOGGER_CHARS),
        (&["properties", "transaction"], limits::MAX_TRANSACTION_CHARS),
        (&["properties", "server_name"], limits::MAX_SERVER_NAME_CHARS),
        (&["properties", "dist"], limits::MAX_DIST_CHARS),
        (
            &["properties", "fingerprint", "items"],
            limits::MAX_FINGERPRINT_PART_CHARS,
        ),
        (
            &["$defs", "message", "properties", "message"],
            limits::MAX_MESSAGE_CHARS,
        ),
        (
            &["$defs", "mechanism", "properties", "type"],
            limits::MAX_MECHANISM_TYPE_CHARS,
        ),
        (
            &["$defs", "mechanism", "properties", "source"],
            limits::MAX_MECHANISM_TYPE_CHARS,
        ),
        (
            &["$defs", "mechanism", "properties", "description"],
            limits::MAX_MESSAGE_CHARS,
        ),
        (
            &["$defs", "exceptionValue", "properties", "type"],
            limits::MAX_EXCEPTION_TYPE_CHARS,
        ),
        (
            &["$defs", "exceptionValue", "properties", "module"],
            limits::MAX_EXCEPTION_TYPE_CHARS,
        ),
        (&["$defs", "frame", "properties", "filename"], limits::MAX_PATH_CHARS),
        (&["$defs", "frame", "properties", "abs_path"], limits::MAX_PATH_CHARS),
        (&["$defs", "frame", "properties", "module"], limits::MAX_SYMBOL_CHARS),
        (&["$defs", "frame", "properties", "function"], limits::MAX_SYMBOL_CHARS),
        (
            &["$defs", "breadcrumb", "properties", "type"],
            limits::MAX_BREADCRUMB_TYPE_CHARS,
        ),
        (
            &["$defs", "breadcrumb", "properties", "category"],
            limits::MAX_BREADCRUMB_CATEGORY_CHARS,
        ),
        (
            &["$defs", "breadcrumb", "properties", "message"],
            limits::MAX_BREADCRUMB_MESSAGE_CHARS,
        ),
        (&["$defs", "user", "properties", "id"], limits::MAX_USER_ID_CHARS),
        (&["$defs", "user", "properties", "username"], limits::MAX_USER_ID_CHARS),
        (&["$defs", "user", "properties", "email"], limits::MAX_USER_EMAIL_CHARS),
        (&["$defs", "user", "properties", "name"], limits::MAX_USER_EMAIL_CHARS),
        (
            &["$defs", "user", "properties", "ip_address"],
            limits::MAX_IP_ADDRESS_CHARS,
        ),
        (&["$defs", "request", "properties", "url"], limits::MAX_URL_CHARS),
        (
            &["$defs", "request", "properties", "query_string"],
            limits::MAX_URL_CHARS,
        ),
        (&["$defs", "sdk", "properties", "name"], limits::MAX_SDK_NAME_CHARS),
        (
            &["$defs", "sdk", "properties", "version"],
            limits::MAX_SDK_VERSION_CHARS,
        ),
    ];
    assert_eq!(
        max(&defs["frame"]["properties"]["post_context"]["maxItems"]),
        limits::MAX_CONTEXT_LINES
    );
    for (path, limit) in checks {
        assert_eq!(length(path), limit, "{}", path.join("."));
    }
}
