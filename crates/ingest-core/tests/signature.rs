//! The rule of the signature: two events with one signature always go into one issue. The tests
//! change each part of full events in many ways and compare the signature with the result of the
//! worker, with no source map and with the fixture map.

#![expect(clippy::unwrap_used, reason = "the test helpers stop the test on the first failure")]

use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::Arc;

use ingest_core::finish::finish;
use ingest_core::grouping::Version;
use ingest_core::model::{Endpoint, Level};
use ingest_core::normalize::Received;
use ingest_core::normalize::mothtrap::{self, Batch};
use ingest_core::scrub::Scrubber;
use ingest_core::signature::{MAX_SIGNED_BYTES, Signature, sign};
use ingest_core::symbolicate::{self, Maps, NoMaps, SourceMap};
use ingest_core::time;
use serde_json::{Map, Value, json};

const BUNDLE: &str = "https://shop.example.com/build/assets/app-3f9c2a1b.js";

/// The map of the bundle for release 1.0, as the worker selects it.
struct ForRelease<'a>(Option<&'a str>, Arc<SourceMap>);

impl Maps for ForRelease<'_> {
    fn map_for(&mut self, url: &str, debug_id: Option<&str>) -> Option<Arc<SourceMap>> {
        let by_release = self.0 == Some("1.0") && symbolicate::candidates(url).iter().any(|name| name == BUNDLE);
        (by_release || debug_id.is_some()).then(|| Arc::clone(&self.1))
    }
}

fn map() -> Arc<SourceMap> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/source-maps/dist/app-3f9c2a1b.js.map");
    Arc::new(symbolicate::parse(&std::fs::read(path).unwrap()).unwrap())
}

fn received() -> Received {
    Received {
        event_id: "0198c6b2-3f7a-7e2b-9b57-0c8e4a1d2f35".into(),
        received_at: time::parse_text("2026-12-23T10:00:00Z").unwrap(),
        client_ip: Some("203.0.113.9".into()),
        endpoint: Endpoint::Batch,
    }
}

fn batch() -> Batch {
    Batch {
        sdk: Some(json!({ "name": "mothtrap.test", "version": "1.0.0" })),
        sent_at: None,
    }
}

/// A project with its own PII rules, so the scrubber changes facts that the grouping reads.
fn scrubber() -> Scrubber {
    Scrubber::new(true, Some(&json!([{ "type": "pattern", "value": "ana|luis" }])))
}

fn signature(data: &Value, version: Version) -> Option<Signature> {
    sign(data.to_string().as_bytes(), &batch(), &received(), &scrubber(), version)
}

/// The hashes that select the issue, and the level, the release and the environment that count.
type Issue = (String, Option<String>, Level, Option<String>, Option<String>);

/// The result of the worker with the maps. `None` when the worker drops the event.
fn issue(data: &Value, maps: Option<&Arc<SourceMap>>, version: Version) -> Option<Issue> {
    let raw: Value = serde_json::from_str(&data.to_string()).unwrap();
    let mut event = mothtrap::normalize(&raw, &batch(), &received()).ok()?;
    match maps {
        Some(map) => {
            let release = event.release.clone();
            symbolicate::symbolicate(&mut event, &mut ForRelease(release.as_deref(), Arc::clone(map)))
        }
        None => symbolicate::symbolicate(&mut event, &mut NoMaps),
    };
    let (event, grouping) = finish(event, &scrubber(), version).ok()?;
    Some((
        grouping.fingerprint,
        grouping.secondary_hash,
        event.level,
        event.release,
        event.environment,
    ))
}

/// The other values of one part of an event: each JSON type, an empty value, a NUL character, a
/// long text that the normalizer cuts, a cut at another place, and text that a PII rule changes.
fn other_values(value: &Value) -> Vec<Value> {
    let long = |start: &str| json!(format!("{start}{} end", " a".repeat(5000)));
    let mut values = vec![
        Value::Null,
        json!(""),
        json!("other"),
        json!("{{ default }}"),
        json!("{{ default }}\u{0}"),
        json!("ana"),
        json!("luis"),
        json!("app/node_modules/x.js"),
        json!(BUNDLE),
        json!(7),
        json!(-1),
        json!(1.5),
        json!(true),
        json!(false),
        json!([]),
        json!({}),
        json!([null]),
        json!([value]),
        json!({ "type": value, "message": value }),
        json!({ "template": value }),
        json!({ "formatted": value }),
        long("7"),
        long("7777777"),
    ];
    match value {
        Value::String(text) => {
            values.push(json!(format!("{text}\u{0}")));
            values.push(json!(format!("{text} ")));
            values.push(json!(text.to_uppercase()));
            values.push(json!(format!("{text} 17")));
            values.push(json!(format!("{text} 18")));
        }
        Value::Array(items) => {
            values.push(json!(items.iter().chain(items).collect::<Vec<_>>()));
            values.push(json!(items.iter().rev().collect::<Vec<_>>()));
            values.push(json!(std::iter::repeat_n(items, 300).flatten().collect::<Vec<_>>()));
        }
        // An object as the list of its values: serde reads such a list as a struct.
        Value::Object(map) => values.push(json!(map.values().collect::<Vec<_>>())),
        _ => {}
    }
    values
}

/// Each event with one changed part: a value, a removed key, or a second key that is equal after
/// the normalizer removes the NUL characters.
fn variants(value: &Value) -> Vec<Value> {
    let mut all = other_values(value);
    match value {
        Value::Object(map) => {
            for (key, item) in map {
                for other in variants(item) {
                    let mut changed = map.clone();
                    changed.insert(key.clone(), other);
                    all.push(Value::Object(changed));
                }
                let mut removed = map.clone();
                removed.remove(key);
                all.push(Value::Object(removed));
                for other in [json!(["junk"]), json!("junk"), json!([{ "type": "Junk" }])] {
                    let mut twice: Map<String, Value> = map.clone();
                    twice.insert(format!("{key}\u{0}"), other);
                    all.push(Value::Object(twice));
                }
            }
        }
        Value::Array(items) => {
            for (index, item) in items.iter().enumerate() {
                let with = |other: Option<Value>| {
                    let mut changed = items.clone();
                    changed.splice(index..=index, other);
                    Value::Array(changed)
                };
                all.extend(variants(item).into_iter().map(|other| with(Some(other))));
                all.push(with(None));
            }
        }
        _ => {}
    }
    all
}

/// An error with a chain of three exceptions. The last one has no type.
fn error(platform: &str, frames: &Value) -> Value {
    json!({
        "platform": platform,
        "level": "error",
        "release": "1.0",
        "dist": "a",
        "environment": "production",
        "transaction": "POST /pay",
        "message": { "template": "Order {} failed", "formatted": "Order 17 of ana failed" },
        "exceptions": [
            { "type": "PayError", "message": "Order 17 of ana failed", "module": "App", "frames": frames,
              "mechanism": { "type": "generic", "handled": false } },
            { "type": "DbError", "message": "The disk is full", "frames": [
                { "file": "/srv/app/vendor/lib/Db.php", "abs_path": "/srv/app/vendor/lib/Db.php", "function": "query", "line": 5 }
            ]},
            { "message": "No type 3", "frames": [{ "file": "app/Own.php", "function": "own", "in_app": true }] },
        ],
        "tags": { "a": "b" },
        "user": { "id": "7" },
        "extra": { "nested": [1, { "b": null }] },
    })
}

/// Full events: a server error, an error with library frames only, an error of a browser and of
/// Node that a source map changes, and events with a message or a fingerprint.
fn events() -> Vec<Value> {
    let script = json!([
        { "file": BUNDLE, "abs_path": BUNDLE, "function": "e", "line": 1, "column": 48, "in_app": true },
        { "file": BUNDLE, "abs_path": BUNDLE, "line": 1, "column": 134, "in_app": true },
        { "file": "<anonymous>", "function": "Array.map", "in_app": false },
        { "file": BUNDLE, "module": "app", "function": "t", "line": 1, "column": 127 },
    ]);
    let alone = |platform: &str, frames: Value| {
        let mut event = error(platform, &frames);
        let first = event["exceptions"][0].take();
        event["exceptions"] = json!([first]);
        event
    };
    let mut node = alone("node", script.clone());
    node["debug_meta"] = json!({ "images": [
        { "type": "sourcemap", "code_file": BUNDLE, "debug_id": "8b0f2c1d-3e4f-45a6-b7c8-d9e0f1a2b3c4" }
    ]});
    let mut marked = alone(
        "php",
        json!([{ "file": "app/Pay.php", "function": "pay", "in_app": true }]),
    );
    marked["fingerprint"] = json!(["{{ default }}", "pay"]);

    vec![
        error(
            "php",
            &json!([{ "file": "app/Pay.php", "abs_path": "/srv/app/Pay.php", "module": "App\\Pay", "function": "pay", "line": 9, "in_app": true }]),
        ),
        alone(
            "php",
            json!([{ "file": "vendor/a/Db.php", "abs_path": "", "function": "query" }]),
        ),
        alone("javascript", script),
        node,
        marked,
        json!({ "level": "warning", "message": "Slow query 12 ms", "fingerprint": ["a", "b"] }),
        json!({ "message": "Slow query 12 ms" }),
    ]
}

#[test]
fn one_signature_is_always_one_issue() {
    one_signature_is_one_issue(Version::One);
}

#[test]
fn one_signature_is_always_one_issue_in_version_2() {
    one_signature_is_one_issue(Version::Two);
}

fn one_signature_is_one_issue(version: Version) {
    let map = map();
    let mut issues: HashMap<Signature, (Value, [Option<Issue>; 2])> = HashMap::new();
    let (mut shared, mut unsigned) = (0, 0);
    let mut fingerprints = HashSet::new();

    // One thread for each event: a debug build is slow.
    let results: Vec<_> = std::thread::scope(|scope| {
        let work = |event: Value| {
            let map = &map;
            scope.spawn(move || {
                std::iter::once(event.clone())
                    .chain(variants(&event))
                    .map(|data| {
                        let result = [issue(&data, None, version), issue(&data, Some(map), version)];
                        (signature(&data, version), result, data)
                    })
                    .collect::<Vec<_>>()
            })
        };
        let mut threads = Vec::new();
        for event in events() {
            threads.push(work(event));
        }
        threads.into_iter().flat_map(|thread| thread.join().unwrap()).collect()
    });

    for (signature, result, data) in results {
        let Some(signature) = signature else {
            unsigned += 1;
            continue;
        };
        fingerprints.extend(result.iter().flatten().map(|issue| issue.0.clone()));
        if let Some((first, expected)) = issues.get(&signature) {
            shared += 1;
            assert_eq!(expected, &result, "one signature and two issues:\n{first}\n{data}");
        } else {
            issues.insert(signature, (data, result));
        }
    }

    // The test compares many events: a signature with too many facts does not pass by accident.
    assert!(fingerprints.len() > 500, "{} fingerprints", fingerprints.len());
    assert!(shared > 1000, "{shared} events share a signature");
    assert!(unsigned > 0, "an event that is not an object has no signature");
}

#[test]
fn the_events_of_a_loop_have_one_signature() {
    for event in events() {
        let mut next = event.clone();
        next["timestamp"] = json!("2026-12-23T10:00:01Z");
        next["user"] = json!({ "id": 8 });
        next["extra"] = json!({ "nested": [1, 2, 3] });
        for version in [Version::One, Version::Two] {
            assert_eq!(
                signature(&event, version).expect("a signature"),
                signature(&next, version).unwrap()
            );
        }
    }

    // The message does not select the issue of an error with app frames.
    let pay = |message: &str| {
        json!({ "platform": "php", "exceptions": [{ "type": "PayError", "message": message, "frames": [
            { "file": "app/Pay.php", "function": "pay", "in_app": true }
        ]}]})
    };
    for version in [Version::One, Version::Two] {
        assert_eq!(
            signature(&pay("Order 17 of eva failed"), version),
            signature(&pay("Card of max declined"), version)
        );
    }
}

/// The JSON of a frame does not tell why the frame is not a frame of the app, and version 1 reads
/// the reason after the source maps.
#[test]
fn the_reason_of_a_frame_outside_the_app_is_in_the_signature() {
    let native = json!({ "function": "JSON.parse" });
    let library = json!({ "function": "JSON.parse", "in_app": false });
    let bundle =
        json!({ "file": "app.js", "abs_path": BUNDLE, "function": "n", "line": 1, "column": 9, "in_app": false });
    let of = |first: &Value, last: &Value| error("javascript", &json!([first, bundle, last]));
    assert_ne!(
        signature(&of(&native, &library), Version::One).unwrap(),
        signature(&of(&library, &native), Version::One).unwrap()
    );
}

#[test]
fn a_doubt_gives_no_signature() {
    let of = |text: &str| sign(text.as_bytes(), &batch(), &received(), &scrubber(), Version::Two);

    assert!(of("{}").is_some());
    assert!(of("[]").is_none());
    assert!(of("{").is_none());
    assert!(of(&json!({ "extra": { "a": "x".repeat(MAX_SIGNED_BYTES) } }).to_string()).is_none());
}
