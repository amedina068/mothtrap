//! The normalization applies the size limits before it maps the input
//! (v0.3.6). `OLD_OUTPUT_SHA256` is the SHA-256 of the output of the old
//! code (main at aaba669), which mapped all the input and then applied the
//! limits. The new code must give the same output for the same input. The
//! hash keeps a 2 MB output out of the repository.
//!
//! The inputs have more exceptions, frames, breadcrumbs and source lines
//! than the limits, with items that are not objects or that the
//! normalization skips.

#![expect(clippy::unwrap_used, reason = "the test helpers stop the test on the first failure")]

use std::fmt::Write as _;

use ingest_core::model::Endpoint;
use ingest_core::normalize::{self, Received};
use ingest_core::time;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

/// The SHA-256 of the compact JSON of `outputs()` on the old code.
const OLD_OUTPUT_SHA256: &str = "27873d03895c2d658b81cc8c9fb3d0743511b6cd66b22fe9be870020a4cb86ca";

fn received(endpoint: Endpoint) -> Received {
    Received {
        event_id: "7c9e6679-7425-44de-944b-e07fc1f90ae7".into(),
        received_at: time::parse_text("2026-12-11T10:00:01Z").unwrap(),
        client_ip: Some("203.0.113.9".into()),
        endpoint,
    }
}

fn lines(count: usize, tag: &str) -> Value {
    (0..count)
        .map(|n| {
            if n % 4 == 3 {
                json!(n)
            } else {
                json!(format!("{tag} line {n}"))
            }
        })
        .collect()
}

fn sentry_frames(count: usize, seed: usize) -> Value {
    (0..count)
        .map(|n| match (n + seed) % 7 {
            0 => json!("not a frame"),
            1 => json!({}),
            _ => json!({
                "filename": format!("app/f{n}.py"),
                "function": format!("fn_{seed}_{n}"),
                "lineno": n,
                "in_app": n % 3 == 0,
                "pre_context": lines(n % 9, "pre"),
                "context_line": format!("line {n}"),
                "post_context": lines((n + 4) % 9, "post"),
            }),
        })
        .collect()
}

fn sentry_input() -> Value {
    let exceptions: Vec<Value> = (0..20)
        .map(|n| match n % 5 {
            0 => json!({"module": "no type and no value"}),
            1 => json!(42),
            _ => json!({"type": format!("E{n}"), "value": format!("v{n}"),
                        "stacktrace": {"frames": sentry_frames(300 + n * 7, n)}}),
        })
        .collect();
    let crumbs: Vec<Value> = (0..140)
        .map(|n| match n % 9 {
            0 => json!(null),
            1 => json!("not a crumb"),
            _ => json!({"message": format!("crumb {n}"), "timestamp": 1_796_983_200 + n, "category": "c"}),
        })
        .collect();
    json!({
        "exception": {"values": exceptions},
        "stacktrace": {"frames": sentry_frames(320, 3)},
        "breadcrumbs": {"values": crumbs},
    })
}

fn rollbar_frames(count: usize, seed: usize) -> Value {
    (0..count)
        .map(|n| match (n + seed) % 6 {
            0 => json!([1, 2]),
            _ => json!({
                "filename": format!("/srv/app/f{n}.py"),
                "method": format!("m_{seed}_{n}"),
                "lineno": n,
                "code": format!("code {n}"),
                "context": {"pre": lines(n % 8, "pre"), "post": lines((n + 3) % 8, "post")},
            }),
        })
        .collect()
}

fn rollbar_inputs() -> Vec<Value> {
    let chain: Vec<Value> = (0..15)
        .map(|n| match n % 4 {
            0 => json!({"exception": {}}),
            _ => json!({"exception": {"class": format!("E{n}"), "message": format!("m{n}")},
                        "frames": rollbar_frames(305 + n * 3, n)}),
        })
        .collect();
    let telemetry: Vec<Value> = (0..130)
        .map(|n| match n % 8 {
            0 => json!("not an item"),
            1 => json!({"type": "log", "body": {"message": format!("log {n}")}, "timestamp_ms": 1_796_983_200_000_u64 + n}),
            2 => json!({"type": "network", "body": {"subtype": "xhr", "url": "/x"}}),
            _ => json!({"type": "manual", "body": {"message": format!("manual {n}")}, "level": "debug"}),
        })
        .collect();
    vec![
        json!({"data": {"server": {"root": "/srv/app"}, "body": {"trace_chain": chain, "telemetry": telemetry}}}),
        json!({"data": {"body": {"trace": {"exception": {"class": "E"}, "frames": rollbar_frames(400, 1)}}}}),
    ]
}

fn outputs() -> Value {
    let mut events = vec![
        serde_json::to_value(normalize::sentry::normalize(&sentry_input(), &received(Endpoint::Envelope)).unwrap())
            .unwrap(),
    ];
    for input in rollbar_inputs() {
        events.push(
            serde_json::to_value(normalize::rollbar::normalize(&input, &received(Endpoint::Item)).unwrap()).unwrap(),
        );
    }
    Value::Array(events)
}

fn sha256(value: &Value) -> String {
    Sha256::digest(serde_json::to_string(value).unwrap())
        .iter()
        .fold(String::new(), |mut hex, byte| {
            let _ = write!(hex, "{byte:02x}");
            hex
        })
}

#[test]
fn the_output_is_the_same_as_the_output_of_the_old_code() {
    let actual = outputs();
    let events = actual.as_array().unwrap();
    assert_eq!(events.len(), 3);
    // The inputs are larger than the limits.
    assert_eq!(events[0]["exception"]["values"].as_array().unwrap().len(), 10);
    assert_eq!(events[0]["stacktrace"]["frames"].as_array().unwrap().len(), 250);
    assert_eq!(events[0]["breadcrumbs"].as_array().unwrap().len(), 100);
    assert_eq!(events[1]["breadcrumbs"].as_array().unwrap().len(), 100);
    assert_eq!(
        events[2]["exception"]["values"][0]["stacktrace"]["frames"]
            .as_array()
            .unwrap()
            .len(),
        250
    );
    for value in events[0]["exception"]["values"].as_array().unwrap() {
        assert_eq!(value["stacktrace"]["frames"].as_array().unwrap().len(), 250);
    }
    assert_eq!(sha256(&actual), OLD_OUTPUT_SHA256, "the output changed");
}
