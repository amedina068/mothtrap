//! The ingest protocol v1 (`docs/ingest-v1.md`): the copy of the protocol,
//! the schema limits, the golden batches and the error code anchors.
//!
//! The protocol repo `amedina068/mothtrap-protocol` is the source of truth.
//! These tests make sure that the copies in this repo did not drift, that
//! `limits.rs` has each limit of the schema, and that each golden batch
//! normalizes to its expected events.

#![expect(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "the test helpers stop the test on the first failure"
)]

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write;
use std::fs;
use std::path::{Path, PathBuf};

use ingest_core::grouping::{self, Grouping, Version};
use ingest_core::limits;
use ingest_core::model::{Endpoint, Event};
use ingest_core::normalize::mothtrap::{self, Batch};
use ingest_core::normalize::{self, Received};
use ingest_core::scrub::Scrubber;
use ingest_core::symbolicate;
use ingest_core::time;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

/// The hashes of version 1, with the title and the culprit.
fn group(event: &Event) -> Grouping {
    let (fingerprint, secondary_hash) = grouping::hashes(event, Version::One);
    Grouping {
        fingerprint,
        secondary_hash,
        ..grouping::group(event)
    }
}

/// The protocol tag that `docs/ingest-v1.md` and `docs/ingest-v1.schema.json` copy.
const PROTOCOL_TAG: &str = "protocol-v1.4.0";
/// The SHA-256 of `protocol/PROTOCOL.md` at `PROTOCOL_TAG`.
const PROTOCOL_SHA256: &str = "4d65c94a23352904d2411762a91c156bace364eff2edf1e939d6c16876c23b5d";
/// The `$id` of the schema: the URL in the protocol repo.
const SCHEMA_ID: &str = "https://github.com/amedina068/mothtrap-protocol/raw/main/protocol/ingest-v1.schema.json";

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn read(path: &str) -> String {
    fs::read_to_string(root().join(path)).unwrap_or_else(|error| panic!("{path}: {error}"))
}

fn json_file(path: &str) -> Value {
    serde_json::from_str(&read(path)).unwrap_or_else(|error| panic!("{path}: {error}"))
}

fn schema() -> Value {
    json_file("docs/ingest-v1.schema.json")
}

fn end_marker() -> String {
    format!("<!-- protocol/PROTOCOL.md at {PROTOCOL_TAG}: end -->")
}

/// The text of `docs/ingest-v1.md` between the start marker and the end
/// marker: the copy of `protocol/PROTOCOL.md`.
fn protocol_copy() -> String {
    let doc = read("docs/ingest-v1.md");
    let start = format!("<!-- protocol/PROTOCOL.md at {PROTOCOL_TAG}: start -->\n");
    let from = doc.find(&start).expect("the start marker") + start.len();
    let to = doc.find(&end_marker()).expect("the end marker");
    doc[from..to].to_owned()
}

/// The part of `docs/ingest-v1.md` after the copy: the facts of this server.
fn server_facts() -> String {
    let doc = read("docs/ingest-v1.md");
    doc[doc.find(&end_marker()).expect("the end marker")..].to_owned()
}

/// The error codes of section 6 of the protocol: the codes of the error
/// table and of the item error table.
fn error_codes() -> BTreeSet<String> {
    let copy = protocol_copy();
    let from = copy.find("## 6. Responses and error codes").unwrap();
    let to = copy.find("## 7. Rate limits").unwrap();
    let mut codes = BTreeSet::new();
    for line in copy[from..to].lines() {
        let cells: Vec<&str> = line.split('|').map(str::trim).collect();
        // `| status | code | cause | action |` or `| code | cause |`.
        let code = match cells.as_slice() {
            ["", status, code, _, _, ""] if status.starts_with('`') => code,
            ["", code, _, ""] if code.starts_with('`') => code,
            _ => continue,
        };
        let code = code.trim_matches('`');
        // The header row of the item error table is `| `code` | Cause |`.
        if code != "code" {
            codes.insert(code.to_owned());
        }
    }
    codes
}

#[test]
fn the_doc_is_the_protocol_of_the_tag() {
    let digest = Sha256::digest(protocol_copy().as_bytes());
    let hex = digest.iter().fold(String::new(), |mut hex, byte| {
        write!(hex, "{byte:02x}").unwrap();
        hex
    });

    assert_eq!(
        hex, PROTOCOL_SHA256,
        "docs/ingest-v1.md is not the same as protocol/PROTOCOL.md of {PROTOCOL_TAG}. \
         Change the protocol repo, make a new tag, and copy the file again."
    );
}

#[test]
fn the_schema_file_is_the_schema_of_the_protocol() {
    let copy = protocol_copy();
    let section = &copy[copy.find("## 11. The JSON Schema").unwrap()..];
    let from = section.find("```json\n").unwrap() + "```json\n".len();
    let to = from + section[from..].find("```").unwrap();
    let embedded: Value = serde_json::from_str(&section[from..to]).unwrap();

    assert_eq!(schema(), embedded);
    assert_eq!(schema()["$id"], SCHEMA_ID);
}

#[test]
fn each_error_code_has_an_anchor() {
    let codes = error_codes();
    assert_eq!(codes.len(), 27, "{codes:?}");

    let facts = server_facts();
    for code in &codes {
        assert!(
            facts.contains(&format!("<a id=\"{code}\"></a>`{code}`")),
            "docs/ingest-v1.md has no anchor for {code}"
        );
    }
    assert_eq!(
        facts.matches("<a id=\"").count(),
        codes.len(),
        "each anchor is a code of section 6"
    );
}

#[test]
fn the_openapi_document_names_each_error_code() {
    let openapi = read("docs/api/ingest-v1.openapi.yaml");

    assert!(openapi.contains("$ref: '../ingest-v1.schema.json'"));
    for code in error_codes() {
        assert!(
            openapi.contains(&format!("- {code}\n")),
            "docs/api/ingest-v1.openapi.yaml does not list {code}"
        );
    }
}

/// Each limit of the schema: the JSON pointer of the schema object, the
/// keyword and the value. A `pattern` of the form `^[...]{1,N}$` gives N.
fn schema_limits(node: &Value, pointer: &str, found: &mut BTreeMap<(String, &'static str), usize>) {
    match node {
        Value::Object(map) => {
            for keyword in ["maxLength", "maxItems"] {
                if let Some(value) = map.get(keyword) {
                    let value = usize::try_from(value.as_u64().unwrap()).unwrap();
                    found.insert((pointer.to_owned(), keyword), value);
                }
            }
            if let Some(Value::String(pattern)) = map.get("pattern")
                && let Some(max) = pattern_length(pattern)
            {
                found.insert((pointer.to_owned(), "pattern"), max);
            }
            for (key, value) in map {
                schema_limits(value, &format!("{pointer}/{key}"), found);
            }
        }
        Value::Array(items) => {
            for (index, value) in items.iter().enumerate() {
                schema_limits(value, &format!("{pointer}/{index}"), found);
            }
        }
        _ => {}
    }
}

/// N of a pattern `^[...]{1,N}$`.
fn pattern_length(pattern: &str) -> Option<usize> {
    let rest = pattern.strip_prefix("^[")?.strip_suffix("}$")?;
    let (class, count) = rest.split_once("]{1,")?;
    if class.contains(']') {
        return None;
    }
    count.parse().ok()
}

/// Each limit of the schema must have its constant. A new limit in the
/// schema fails this test until `limits.rs` has a constant for it.
#[test]
fn the_schema_limits_match_limits_rs() {
    let ml = "maxLength";
    let mi = "maxItems";
    let pt = "pattern";
    let expected: [(&str, &str, usize); 53] = [
        ("/properties/items", mi, limits::http::MAX_BATCH_ITEMS),
        ("/$defs/sdk/properties/name", ml, limits::v1::MAX_SDK_NAME_CHARS),
        ("/$defs/sdk/properties/version", ml, limits::v1::MAX_SDK_VERSION_CHARS),
        (
            "/$defs/sdk/properties/integrations/items",
            ml,
            limits::v1::MAX_SDK_INTEGRATION_CHARS,
        ),
        (
            "/$defs/sdk/properties/packages/items/properties/name",
            ml,
            limits::v1::MAX_SDK_PACKAGE_NAME_CHARS,
        ),
        (
            "/$defs/sdk/properties/packages/items/properties/version",
            ml,
            limits::v1::MAX_SDK_VERSION_CHARS,
        ),
        ("/$defs/item/properties/type", pt, limits::v1::MAX_ITEM_TYPE_CHARS),
        ("/$defs/event/properties/platform", pt, limits::MAX_PLATFORM_CHARS),
        ("/$defs/event/properties/logger", ml, limits::MAX_LOGGER_CHARS),
        ("/$defs/event/properties/transaction", ml, limits::MAX_TRANSACTION_CHARS),
        ("/$defs/event/properties/server_name", ml, limits::MAX_SERVER_NAME_CHARS),
        ("/$defs/event/properties/release", ml, limits::MAX_RELEASE_CHARS),
        ("/$defs/event/properties/dist", ml, limits::MAX_DIST_CHARS),
        ("/$defs/event/properties/environment", ml, limits::MAX_ENVIRONMENT_CHARS),
        ("/$defs/event/properties/exceptions", mi, limits::MAX_EXCEPTIONS),
        ("/$defs/event/properties/breadcrumbs", mi, limits::MAX_BREADCRUMBS),
        (
            "/$defs/event/properties/tags/propertyNames",
            ml,
            limits::MAX_TAG_KEY_CHARS,
        ),
        (
            "/$defs/event/properties/tags/additionalProperties",
            ml,
            limits::MAX_TAG_VALUE_CHARS,
        ),
        (
            "/$defs/event/properties/fingerprint/items",
            ml,
            limits::v1::MAX_FINGERPRINT_PART_CHARS,
        ),
        (
            "/$defs/event/properties/debug_meta/properties/images",
            mi,
            symbolicate::MAX_DEBUG_IMAGES,
        ),
        (
            "/$defs/event/properties/debug_meta/properties/images/items/properties/code_file",
            ml,
            limits::MAX_PATH_CHARS,
        ),
        ("/$defs/message/properties/formatted", ml, limits::MAX_MESSAGE_CHARS),
        ("/$defs/message/properties/template", ml, limits::MAX_MESSAGE_CHARS),
        ("/$defs/exception/properties/type", ml, limits::MAX_EXCEPTION_TYPE_CHARS),
        ("/$defs/exception/properties/message", ml, limits::MAX_MESSAGE_CHARS),
        (
            "/$defs/exception/properties/module",
            ml,
            limits::MAX_EXCEPTION_TYPE_CHARS,
        ),
        (
            "/$defs/exception/properties/mechanism/properties/type",
            ml,
            limits::v1::MAX_MECHANISM_TYPE_CHARS,
        ),
        (
            "/$defs/exception/properties/mechanism/properties/source",
            ml,
            limits::v1::MAX_MECHANISM_SOURCE_CHARS,
        ),
        ("/$defs/frames", mi, limits::MAX_FRAMES),
        ("/$defs/frame/properties/function", ml, limits::v1::MAX_FUNCTION_CHARS),
        ("/$defs/frame/properties/module", ml, limits::MAX_SYMBOL_CHARS),
        ("/$defs/frame/properties/file", ml, limits::MAX_PATH_CHARS),
        ("/$defs/frame/properties/abs_path", ml, limits::MAX_PATH_CHARS),
        (
            "/$defs/frame/properties/context/properties/pre",
            mi,
            limits::MAX_CONTEXT_LINES,
        ),
        (
            "/$defs/frame/properties/context/properties/pre/items",
            ml,
            limits::MAX_CONTEXT_LINE_CHARS,
        ),
        (
            "/$defs/frame/properties/context/properties/line",
            ml,
            limits::MAX_CONTEXT_LINE_CHARS,
        ),
        (
            "/$defs/frame/properties/context/properties/post",
            mi,
            limits::MAX_CONTEXT_LINES,
        ),
        (
            "/$defs/frame/properties/context/properties/post/items",
            ml,
            limits::MAX_CONTEXT_LINE_CHARS,
        ),
        (
            "/$defs/breadcrumb/properties/category",
            ml,
            limits::MAX_BREADCRUMB_CATEGORY_CHARS,
        ),
        (
            "/$defs/breadcrumb/properties/message",
            ml,
            limits::v1::MAX_BREADCRUMB_MESSAGE_CHARS,
        ),
        ("/$defs/user/properties/id", ml, limits::MAX_USER_ID_CHARS),
        ("/$defs/user/properties/email", ml, limits::MAX_USER_EMAIL_CHARS),
        ("/$defs/user/properties/username", ml, limits::MAX_USER_ID_CHARS),
        ("/$defs/user/properties/name", ml, limits::MAX_USER_EMAIL_CHARS),
        ("/$defs/user/properties/ip_address", ml, limits::MAX_IP_ADDRESS_CHARS),
        ("/$defs/request/properties/method", pt, limits::MAX_METHOD_CHARS),
        ("/$defs/request/properties/url", ml, limits::MAX_URL_CHARS),
        ("/$defs/deploy/properties/release", ml, limits::MAX_RELEASE_CHARS),
        (
            "/$defs/deploy/properties/environment",
            ml,
            limits::MAX_ENVIRONMENT_CHARS,
        ),
        (
            "/$defs/deploy/properties/commit/properties/repository",
            ml,
            limits::v1::MAX_REPOSITORY_CHARS,
        ),
        ("/$defs/deploy/properties/name", ml, limits::v1::MAX_DEPLOY_NAME_CHARS),
        ("/$defs/deploy/properties/url", ml, limits::MAX_URL_CHARS),
        (
            "/$defs/request/properties/query/oneOf/0",
            ml,
            limits::v1::MAX_QUERY_STRING_CHARS,
        ),
    ];
    let expected: BTreeMap<(String, &str), usize> = expected
        .into_iter()
        .map(|(pointer, keyword, value)| ((pointer.to_owned(), keyword), value))
        .collect();

    let mut found = BTreeMap::new();
    schema_limits(&schema(), "", &mut found);

    assert_eq!(found, expected);
}

/// The HTTP limits and the SDK budget of section 9 of the protocol.
#[test]
fn the_limits_match_section_9() {
    assert_eq!(limits::http::MAX_BATCH_BYTES, 20 * 1024 * 1024);
    assert_eq!(limits::http::MAX_BATCH_ITEMS, 100);
    assert_eq!(limits::MAX_EVENT_BYTES, 1024 * 1024);
    assert_eq!(limits::http::MAX_BODY_BYTES, 50 * 1024 * 1024);
    assert_eq!(limits::MAX_DEPTH, 5);
    assert_eq!(limits::MAX_FREE_STRING_CHARS, 1024);
}

/// One golden pair of `tests/fixtures/raw/pairs-v1.json`.
struct Pair {
    raw: String,
    batch: Value,
    expected: Vec<(String, Value)>,
    received_at: String,
    client_ip: String,
}

fn pairs() -> Vec<Pair> {
    let pairs = json_file("tests/fixtures/raw/pairs-v1.json");
    pairs["pairs"]
        .as_array()
        .unwrap()
        .iter()
        .map(|pair| {
            let raw = pair["raw"].as_str().unwrap().to_owned();
            Pair {
                batch: json_file(&format!("tests/fixtures/raw/{raw}")),
                expected: pair["expected"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|name| {
                        let name = name.as_str().unwrap();
                        (name.to_owned(), json_file(&format!("tests/fixtures/events/{name}")))
                    })
                    .collect(),
                received_at: pair["received_at"].as_str().unwrap().to_owned(),
                client_ip: pair["client_ip"].as_str().unwrap().to_owned(),
                raw,
            }
        })
        .collect()
}

/// The names of the JSON files that start with `rustybar-` in a fixture folder.
fn mothtrap_files(folder: &str) -> BTreeSet<String> {
    fs::read_dir(root().join("tests/fixtures").join(folder))
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .filter(|name| name.starts_with("rustybar-") && Path::new(name).extension().is_some_and(|ext| ext == "json"))
        .collect()
}

#[test]
fn each_golden_file_is_in_a_pair() {
    let pairs = pairs();
    assert_eq!(pairs.len(), 6);

    let raw: BTreeSet<String> = pairs.iter().map(|pair| pair.raw.clone()).collect();
    assert_eq!(raw, mothtrap_files("raw"));
    let events: BTreeSet<String> = pairs
        .iter()
        .flat_map(|pair| pair.expected.iter().map(|(name, _)| name.clone()))
        .collect();
    assert_eq!(events, mothtrap_files("events"));

    for pair in &pairs {
        let items: Vec<&Value> = pair.batch["items"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|item| item["type"] == "event")
            .collect();
        assert_eq!(items.len(), pair.expected.len(), "{}", pair.raw);
        for (item, (name, event)) in items.iter().zip(&pair.expected) {
            assert_eq!(event["event_id"], item["id"], "{name}");
            assert_eq!(event["received_at"], pair.received_at.as_str(), "{name}");
            assert_eq!(event["sdk"], pair.batch["sdk"], "{name}");
            assert_eq!(
                event["source"],
                json!({"protocol": "rustybar", "endpoint": "batch"}),
                "{name}"
            );
        }
    }
    let batches = pairs.iter().filter(|pair| pair.expected.len() > 1).count();
    assert_eq!(batches, 1, "one batch has more than one event");
}

fn validator() -> (boon::Schemas, boon::SchemaIndex) {
    let mut schemas = boon::Schemas::new();
    let mut compiler = boon::Compiler::new();
    compiler.enable_format_assertions();
    compiler.add_resource(SCHEMA_ID, schema()).unwrap();
    let index = compiler.compile(SCHEMA_ID, &mut schemas).unwrap();
    (schemas, index)
}

#[test]
fn each_golden_batch_matches_the_schema() {
    let (schemas, index) = validator();
    for pair in pairs() {
        if let Err(error) = schemas.validate(&pair.batch, index) {
            panic!("{} does not match the schema: {error:#}", pair.raw);
        }
    }
}

/// The Postman collection sends the examples of the `OpenAPI` document, so each one must be a
/// valid batch: the event and the deploy.
#[test]
fn the_openapi_examples_match_the_schema() {
    let (schemas, index) = validator();
    let openapi = json_file("docs/api/ingest-v1.openapi.json");
    let examples = &openapi["paths"]["/batch"]["post"]["requestBody"]["content"]["application/json"]["examples"];

    for name in ["event", "deploy"] {
        let example = &examples[name]["value"];
        assert!(example.is_object(), "the batch operation has the example {name}");
        if let Err(error) = schemas.validate(example, index) {
            panic!("the example {name} of docs/api/ingest-v1.openapi.json does not match the schema: {error:#}");
        }
    }
}

#[test]
fn the_schema_refuses_a_batch_that_breaks_a_rule() {
    let (schemas, index) = validator();
    let batch = pairs().remove(0).batch;
    let cases: [(&str, &str, Value); 4] = [
        ("no items", "/items", json!([])),
        ("an id that is not a UUID", "/items/0/id", json!("42")),
        ("an unknown level", "/items/0/data/level", json!("loud")),
        ("a time with no zone", "/sent_at", json!("2026-12-16T10:00:00")),
    ];
    for (case, pointer, value) in cases {
        let mut bad = batch.clone();
        *bad.pointer_mut(pointer).unwrap() = value;
        assert!(schemas.validate(&bad, index).is_err(), "{case}");
    }
}

#[test]
fn each_expected_event_matches_the_model_and_the_pii_rules() {
    for pair in pairs() {
        for (name, expected) in &pair.expected {
            let json = expected.clone();
            let event: Event = serde_json::from_value(json.clone()).unwrap_or_else(|error| panic!("{name}: {error}"));
            assert_eq!(serde_json::to_value(&event).unwrap(), json, "{name}: round trip");

            let scrubbed = Scrubber::defaults().scrub(event).unwrap();
            assert_eq!(serde_json::to_value(&scrubbed).unwrap(), json, "{name}: the PII rules");
        }
    }
}

/// Normalizes one item of a golden batch, as the worker does with the spool
/// record of the item. The handler gives the id of the item as the event id.
fn normalize_v1(batch: &Value, item: &Value, received_at: &str, client_ip: &str) -> Option<Event> {
    let received = Received {
        event_id: normalize::uuid(item["id"].as_str()?)?,
        received_at: time::parse_text(received_at)?,
        client_ip: Some(client_ip.to_owned()),
        user_agent: None,
        endpoint: Endpoint::Batch,
    };
    let fields = Batch {
        sdk: batch.get("sdk").cloned(),
        sent_at: batch["sent_at"].as_str().map(str::to_owned),
    };
    mothtrap::normalize(&item["data"], &fields, &received).ok()
}

#[test]
fn each_golden_batch_normalizes_to_the_expected_events() {
    let mut compared = 0;
    for pair in pairs() {
        let items = pair.batch["items"].as_array().unwrap();
        for (item, (name, expected)) in items.iter().zip(&pair.expected) {
            let event = normalize_v1(&pair.batch, item, &pair.received_at, &pair.client_ip)
                .unwrap_or_else(|| panic!("{name}: no event"));
            let actual = serde_json::to_value(Scrubber::defaults().scrub(event).unwrap()).unwrap();
            assert_eq!(
                actual,
                *expected,
                "{name}\nactual:   {}\nexpected: {}",
                serde_json::to_string(&actual).unwrap(),
                serde_json::to_string(expected).unwrap()
            );
            compared += 1;
        }
    }
    assert_eq!(compared, 8, "6 batches with 8 events");
}

/// The module rule of JavaScript frames (`docs/ingest-v1.md`, section 13): a new deploy gives
/// new content hashes in the bundle names, and the fingerprint does not change.
#[test]
fn a_new_deploy_of_a_javascript_bundle_keeps_the_fingerprint() {
    let pair = pairs()
        .into_iter()
        .find(|pair| pair.raw == "rustybar-browser-minified.json")
        .unwrap();
    let text = serde_json::to_string(&pair.batch)
        .unwrap()
        .replace("app-3f9c2a1b.js", "app-Dx7k-9aB.js")
        .replace("vendor-9c8b7a6d.js", "vendor-0a1b2c3d.js");
    let next: Value = serde_json::from_str(&text).unwrap();

    let first = normalize_v1(&pair.batch, &pair.batch["items"][0], &pair.received_at, &pair.client_ip).unwrap();
    let second = normalize_v1(&next, &next["items"][0], &pair.received_at, &pair.client_ip).unwrap();

    assert_ne!(first.exception, second.exception, "the file names are new");
    assert_eq!(group(&first).fingerprint, group(&second).fingerprint);
}
