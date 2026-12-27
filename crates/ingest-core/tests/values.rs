//! The limit of 50,000 values of free data for one event (`ingest_core::values`), from the JSON of the
//! SDK to the stored JSON.

#![expect(clippy::unwrap_used, reason = "the test helpers stop the test on the first failure")]

use ingest_core::finish::finish;
use ingest_core::grouping::Grouping;
use ingest_core::model::{Endpoint, Event, FILTERED};
use ingest_core::normalize::Received;
use ingest_core::normalize::mothtrap::{Batch, normalize};
use ingest_core::scrub::Scrubber;
use ingest_core::values::{self, MAX_VALUES, NOTE_KEY};
use serde_json::{Map, Value, json};

fn normalized(data: &Value) -> Event {
    let received = Received {
        event_id: "0f8a3c1e-6b2d-4f7a-9c1e-2d3b4a5c6d7e".into(),
        received_at: ingest_core::time::parse_text("2026-12-16T10:00:01Z").unwrap(),
        client_ip: None,
        user_agent: None,
        endpoint: Endpoint::Batch,
    };
    normalize(data, &Batch::default(), &received).unwrap()
}

/// The stored event, and its grouping.
fn stored(data: &Value) -> (Value, Grouping) {
    let (event, grouping) = finish(normalized(data), &Scrubber::defaults()).unwrap();
    (serde_json::to_value(event).unwrap(), grouping)
}

/// An event of a real app, with more data under `extra.v`.
fn with_extra(value: &Value) -> Value {
    let frames: Vec<Value> = (0..250)
        .map(|n| json!({ "file": format!("app/F{n}.php"), "function": "run", "line": n, "vars": { "id": n } }))
        .collect();
    json!({
        "message": "Order 5 failed",
        "platform": "php",
        "exceptions": [{ "type": "RuntimeException", "message": "Order 5 failed", "frames": frames }],
        "breadcrumbs": [{ "message": "one" }, { "message": "two" }],
        "fingerprint": ["{{ default }}", "orders"],
        "contexts": { "job": { "name": "SendOrder" } },
        "extra": { "v": value, "after": "kept" },
    })
}

fn omitted(event: &Value) -> Option<u64> {
    event["contexts"]["mothtrap"]["values_omitted"].as_u64()
}

/// Each shape of a large event has at most `MAX_VALUES` values, so a read has nothing to cut. The
/// event says how many values it lost, and each list says it too.
#[test]
fn an_event_keeps_at_most_50_000_values_and_says_how_many_it_lost() {
    let keys: Map<String, Value> = (0..80_000).map(|n| (format!("k{n}"), json!(1))).collect();
    let deep = (0..4).fold(json!(1), |inner, _| Value::Array(vec![inner; 20]));
    // The kept items of each shape: a list keeps 10,000 items, or fewer when the items have items.
    let shapes = [
        ("numbers", json!(vec![1; 400_000]), 390_000),
        ("empty objects", json!(vec![json!({}); 250_000]), 240_000),
        ("lists of one", json!(vec![json!([1]); 200_000]), 380_000),
        ("many keys", Value::Object(keys), 70_000),
        ("lists of lists", json!(vec![vec![1; 1_000]; 400]), 390_300),
        ("deep lists", deep, 157_310),
    ];

    for (name, value, lost) in shapes {
        let (event, _) = stored(&with_extra(&value));
        let json = serde_json::to_vec(&event).unwrap();

        assert_eq!(omitted(&event), Some(lost), "{name}");
        assert_eq!(values::read(&json).unwrap(), (event.clone(), 0), "{name}");
        assert_eq!(event["extra"]["after"], "kept", "{name}");
        assert_eq!(event["contexts"]["job"]["name"], "SendOrder", "{name}");
    }

    let (event, _) = stored(&with_extra(&json!(vec![1; 400_000])));
    assert_eq!(event["extra"]["v"][10_000], "390000 more items are not shown");
    assert_eq!(event["extra"]["v"][10_001], Value::Null);
}

/// The other places of free data have the limit too. A `BTreeMap` of texts has its note as a text,
/// and the note for the contexts is a context.
#[test]
fn each_place_of_free_data_has_the_limit() {
    let texts: Map<String, Value> = (0..60_000).map(|n| (format!("k{n}"), json!("v"))).collect();
    let objects: Map<String, Value> = (0..60_000).map(|n| (format!("k{n}"), json!({}))).collect();
    let list = vec![1; 60_000];
    let events = [
        ("/user/data", json!({ "user": { "data": texts } })),
        ("/request/headers", json!({ "request": { "headers": texts } })),
        ("/request/cookies", json!({ "request": { "cookies": texts } })),
        ("/request/env", json!({ "request": { "env": texts } })),
        ("/request/data", json!({ "request": { "body": texts } })),
        ("/modules", json!({ "modules": texts })),
        ("/contexts", json!({ "contexts": objects })),
        ("/contexts/os", json!({ "contexts": { "os": texts } })),
        ("/contexts/app", json!({ "contexts": { "app": texts } })),
        ("/breadcrumbs/0/data", json!({ "breadcrumbs": [{ "data": texts }] })),
        (
            "/exception/values/0/stacktrace/frames/0/vars",
            json!({ "exceptions": [{ "type": "E", "frames": [{ "vars": texts }] }] }),
        ),
        (
            "/exception/values/0/mechanism/data",
            json!({ "exceptions": [{ "type": "E", "mechanism": { "type": "a", "data": texts } }] }),
        ),
        (
            "/message/params",
            json!({ "message": { "formatted": "m", "params": list } }),
        ),
    ];

    for (place, data) in events {
        let (event, _) = stored(&data);
        let part = event.pointer(place).unwrap_or_else(|| panic!("{place}"));
        let note = match part {
            Value::Array(items) => items.last(),
            _ => part.get(NOTE_KEY).map(|note| note.get(NOTE_KEY).unwrap_or(note)),
        };

        assert_eq!(note, Some(&json!("50000 more items are not shown")), "{place}");
        assert_eq!(omitted(&event), Some(50_000), "{place}");
        let json = serde_json::to_vec(&event).unwrap();
        assert_eq!(values::read(&json).unwrap().1, 0, "{place}");
    }
}

/// The limit counts values and not bytes.
#[test]
fn an_event_under_the_limit_does_not_change() {
    for value in [json!(vec![1; MAX_VALUES - 1_000]), json!(vec!["t".repeat(1_000); 900])] {
        let (event, _) = stored(&with_extra(&value));

        assert_eq!(omitted(&event), None);
        assert_eq!(event["extra"]["v"], value);
    }
}

/// The message, the exceptions, the frames, the breadcrumbs and the fingerprint do not change, and the
/// event stays in its issue.
#[test]
fn the_limit_does_not_change_the_issue_of_an_event() {
    let fingerprint = vec!["a"; 60_000];
    let mut long = with_extra(&json!(vec![1; 400_000]));
    let mut short = with_extra(&json!(1));
    for many_parts in [false, true] {
        if many_parts {
            long["fingerprint"] = json!(fingerprint);
            short["fingerprint"] = json!(fingerprint);
        }
        let ((event, grouping), (expected, expected_grouping)) = (stored(&long), stored(&short));

        assert_eq!(omitted(&event), Some(390_000));
        assert_eq!(grouping, expected_grouping);
        for key in ["message", "exception", "breadcrumbs", "fingerprint"] {
            assert_eq!(event[key], expected[key], "{key}");
        }
    }
}

/// The keys that a rule of the scrubber reads stay in an object that loses items.
#[test]
fn a_cut_does_not_hide_a_secret_from_the_rules() {
    let many = |first: Value, last: Value| {
        let mut object: Map<String, Value> = first.as_object().unwrap().clone();
        object.extend((0..60_000).map(|n| (format!("k{n}"), json!(1))));
        object.extend(last.as_object().unwrap().clone());
        object
    };

    // `code` is a secret next to `state`, and in the text of an OAuth request.
    for last in [json!({ "state": "a" }), json!({ "grant_type": "authorization_code" })] {
        let object = many(json!({ "code": "first" }), last.clone());
        let (event, _) = stored(&json!({ "extra": { "payload": object } }));
        assert_eq!(event["extra"]["payload"]["code"], FILTERED, "{last}");
        assert_eq!(omitted(&event), Some(50_001), "{last}");
    }

    // A form body gets the rules of a form.
    let headers = many(
        json!({}),
        json!({ "Content-Type": "application/x-www-form-urlencoded" }),
    );
    let body = "code=abc";
    let (event, _) = stored(&json!({ "request": { "headers": headers, "body": body } }));
    let (expected, _) = stored(&json!({
        "request": { "headers": { "Content-Type": "application/x-www-form-urlencoded" }, "body": body },
    }));
    assert_eq!(event["request"]["data"], expected["request"]["data"]);

    // One random item makes a list a secret. The items that stay do not show that.
    let mut codes = vec![json!("first"); 60_000];
    let event = |codes: &[Value]| stored(&json!({ "extra": { "payload": { "code": codes } } })).0;
    assert_ne!(event(&codes[..5])["extra"]["payload"]["code"], FILTERED);
    codes.push(json!("Zx81Qp07Lm44Rt29"));
    assert_eq!(event(&codes)["extra"]["payload"]["code"], FILTERED);
}
