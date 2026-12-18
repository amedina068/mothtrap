//! The grouping bridge of the migration window (`docs/ingest-v1.md`, section 14). The same PHP
//! error goes through the normalizer of rollbar-php, of sentry-php and of the protocol v1. Each
//! pair must find the issue of the other SDK: by the fingerprint, or by the bridge hashes.

#![expect(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "the test helpers stop the test on the first failure"
)]

use std::fs;
use std::path::{Path, PathBuf};

use ingest_core::grouping::{Bridge, BridgeForm, Grouping, group};
use ingest_core::model::{Endpoint, Event};
use ingest_core::normalize::mothtrap::{self, Batch};
use ingest_core::normalize::{Received, rollbar, sentry};
use ingest_core::time;
use serde_json::{Value, json};

const ROOT: &str = "/var/www/shop";

/// One frame: the path relative to `ROOT`, the line, and the function that holds the line.
type TraceFrame = (&'static str, u64, Option<&'static str>);

/// One exception: the type, the message and the frames, oldest first.
type Thrown<'a> = (&'a str, &'a str, &'a [TraceFrame]);

/// The trace of `docs/ingest-v1.md`, section 14, oldest first.
const CHECKOUT: [TraceFrame; 5] = [
    ("public/index.php", 51, None),
    (
        "vendor/laravel/framework/src/Illuminate/Foundation/Http/Kernel.php",
        145,
        Some("Illuminate\\Foundation\\Http\\Kernel::handle"),
    ),
    (
        "vendor/laravel/framework/src/Illuminate/Routing/ControllerDispatcher.php",
        46,
        Some("Illuminate\\Routing\\ControllerDispatcher::dispatch"),
    ),
    (
        "app/Http/Controllers/CheckoutController.php",
        30,
        Some("App\\Http\\Controllers\\CheckoutController::store"),
    ),
    ("app/Services/Payments.php", 44, Some("App\\Services\\Payments::charge")),
];

/// The cause of the checkout error, oldest first. A PHP trace starts at the `{main}` script, which
/// has no function.
const GATEWAY: [TraceFrame; 4] = [
    ("public/index.php", 51, None),
    (
        "app/Http/Controllers/CheckoutController.php",
        30,
        Some("App\\Http\\Controllers\\CheckoutController::store"),
    ),
    ("app/Services/Payments.php", 40, Some("App\\Services\\Payments::charge")),
    ("app/Gateways/Stripe.php", 12, Some("App\\Gateways\\Stripe::post")),
];

fn received(endpoint: Endpoint) -> Received {
    Received {
        event_id: "7c9e6679-7425-44de-944b-e07fc1f90ae7".into(),
        received_at: time::parse_text("2026-12-16T10:00:00Z").unwrap(),
        client_ip: None,
        endpoint,
    }
}

/// The Rollbar frames, oldest first. Each `method` is the function that the line calls: the
/// function that holds the line of the next newer frame. The frame of the throw has none.
fn rollbar_frames(trace: &[TraceFrame]) -> Value {
    let frames: Vec<Value> = trace
        .iter()
        .enumerate()
        .map(|(index, (path, line, _))| {
            let called = trace.get(index + 1).and_then(|newer| newer.2);
            json!({"filename": format!("{ROOT}/{path}"), "lineno": line, "method": called})
        })
        .collect();
    Value::Array(frames)
}

/// A rollbar-php item. `chain` is newest first: the exception, then its cause.
fn rollbar_php(chain: &[Thrown<'_>]) -> Grouping {
    let traces: Vec<Value> = chain
        .iter()
        .map(|(class, message, trace)| {
            json!({"exception": {"class": class, "message": message}, "frames": rollbar_frames(trace)})
        })
        .collect();
    let body = if let [single] = traces.as_slice() {
        json!({"trace": single})
    } else {
        json!({"trace_chain": traces})
    };
    let item = json!({
        "access_token": "1a2b3c4d5e6f7a8b9c0d1e2f3a4b5c6d",
        "data": {
            "environment": "production",
            "level": "error",
            "language": "php",
            "notifier": {"name": "rollbar-php", "version": "4.2.1"},
            "server": {"root": ROOT, "host": "web-1"},
            "body": body
        }
    });
    group(&rollbar::normalize(&item, &received(Endpoint::Item)).unwrap())
}

/// The `data` object of a v1 event item, through the v1 normalizer.
fn v1_event(data: &Value) -> Event {
    let batch = Batch {
        sdk: Some(json!({"name": "rustybar.php.laravel", "version": "0.1.0"})),
        sent_at: None,
    };
    mothtrap::normalize(data, &batch, &received(Endpoint::Batch)).unwrap()
}

/// The v1 `exceptions`. `chain` and each list of frames are newest first, as the protocol sends
/// them.
fn v1_exceptions(chain: &[Thrown<'_>]) -> Value {
    let exceptions: Vec<Value> = chain
        .iter()
        .map(|(ty, message, trace)| {
            let frames: Vec<Value> = trace
                .iter()
                .rev()
                .map(|(path, line, function)| {
                    json!({"function": function, "file": path, "abs_path": format!("{ROOT}/{path}"), "line": line})
                })
                .collect();
            json!({"type": ty, "message": message, "frames": frames})
        })
        .collect();
    Value::Array(exceptions)
}

fn rustybar_php(chain: &[Thrown<'_>]) -> Grouping {
    group(&v1_event(&json!({
        "level": "error",
        "platform": "php",
        "exceptions": v1_exceptions(chain)
    })))
}

/// A sentry-laravel event. sentry-php names each frame with the function that holds its line.
fn sentry_laravel(ty: &str, message: &str, trace: &[TraceFrame]) -> Grouping {
    let frames: Vec<Value> = trace
        .iter()
        .map(|(path, line, function)| {
            json!({"function": function, "filename": path, "abs_path": format!("{ROOT}/{path}"), "lineno": line})
        })
        .collect();
    let event = json!({
        "event_id": "7c9e6679742544de944be07fc1f90ae7",
        "platform": "php",
        "level": "error",
        "sdk": {"name": "sentry.php.laravel", "version": "4.10.0"},
        "exception": {"values": [{"type": ty, "value": message, "stacktrace": {"frames": frames}}]}
    });
    group(&sentry::normalize(&event, &received(Endpoint::Envelope)).unwrap())
}

fn bridge(grouping: &Grouping) -> &Bridge {
    grouping.bridge.as_ref().expect("a bridge")
}

#[test]
fn rollbar_php_and_rustybar_php_find_each_other_through_the_bridge() {
    let chain: [Thrown<'_>; 1] = [("RuntimeException", "Card declined", &CHECKOUT)];
    let old = rollbar_php(&chain);
    let new = rustybar_php(&chain);

    // The naming forms differ, so the fingerprints differ.
    assert_ne!(old.fingerprint, new.fingerprint);

    // A v1 event finds the issue of rollbar-php, and gives it the v1 fingerprint.
    assert_eq!(bridge(&new).fingerprint, old.fingerprint);
    assert_eq!(bridge(&new).secondary_hash, old.secondary_hash);
    assert_eq!(bridge(&new).form, BridgeForm::RollbarPhp);

    // A rollbar-php event after that finds the issue with the v1 fingerprint.
    assert_eq!(bridge(&old).fingerprint, new.fingerprint);
    assert_eq!(bridge(&old).secondary_hash, new.secondary_hash);
    assert_eq!(bridge(&old).form, BridgeForm::Mothtrap);
}

#[test]
fn a_chained_exception_bridges_in_both_directions() {
    let chain: [Thrown<'_>; 2] = [
        ("RuntimeException", "Card declined", &CHECKOUT),
        ("App\\Gateways\\GatewayError", "HTTP 402", &GATEWAY),
    ];
    let old = rollbar_php(&chain);
    let new = rustybar_php(&chain);
    assert_ne!(old.fingerprint, new.fingerprint);
    assert_eq!(bridge(&new).fingerprint, old.fingerprint);
    assert_eq!(bridge(&old).fingerprint, new.fingerprint);
}

#[test]
fn sentry_laravel_and_rustybar_php_have_one_fingerprint_with_no_bridge() {
    let sentry = sentry_laravel("RuntimeException", "Card declined", &CHECKOUT);
    let new = rustybar_php(&[("RuntimeException", "Card declined", &CHECKOUT)]);
    assert_eq!(sentry.fingerprint, new.fingerprint);
    assert_eq!(sentry.secondary_hash, new.secondary_hash);
    // sentry-php sends the names of the rustybar SDKs, so it needs no bridge.
    assert!(sentry.bridge.is_none());
}

#[test]
fn a_custom_fingerprint_never_bridges() {
    for fingerprint in [json!(["checkout-declined"]), json!(["{{ default }}", "checkout"])] {
        let event = v1_event(&json!({
            "level": "error",
            "platform": "php",
            "fingerprint": fingerprint,
            "exceptions": v1_exceptions(&[("RuntimeException", "Card declined", &CHECKOUT)])
        }));
        assert!(group(&event).bridge.is_none(), "{fingerprint}");
    }
}

#[test]
fn a_v1_message_with_a_template_bridges_to_the_formatted_text() {
    let new = group(&v1_event(&json!({
        "level": "warning",
        "platform": "php",
        "message": {"formatted": "Payment gateway slow: 950 ms", "template": "Payment gateway slow: {duration} ms"}
    })));
    let item = json!({
        "access_token": "1a2b3c4d5e6f7a8b9c0d1e2f3a4b5c6d",
        "data": {
            "level": "warning",
            "language": "php",
            "notifier": {"name": "rollbar-php", "version": "4.2.1"},
            "body": {"message": {"body": "Payment gateway slow: 1200 ms"}}
        }
    });
    let old = group(&rollbar::normalize(&item, &received(Endpoint::Item)).unwrap());
    assert_ne!(new.fingerprint, old.fingerprint);
    assert_eq!(bridge(&new).fingerprint, old.fingerprint);
    assert_eq!(bridge(&new).form, BridgeForm::RollbarPhp);
}

#[test]
fn a_v1_message_with_no_template_needs_no_bridge() {
    let new = group(&v1_event(&json!({
        "level": "warning",
        "platform": "php",
        "message": {"formatted": "Payment gateway slow"}
    })));
    assert!(new.bridge.is_none());
}

fn events_folder() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/events")
}

fn fixture(name: &str) -> Event {
    serde_json::from_str(&fs::read_to_string(events_folder().join(name)).unwrap()).unwrap()
}

/// The bridge applies only to PHP. A browser SDK names a frame with the function that holds the
/// line, as rollbar.js does. The module of a v1 JavaScript frame has no content hash, so a new
/// deploy keeps the fingerprint.
#[test]
fn a_browser_event_has_no_bridge_and_a_new_bundle_hash_keeps_its_fingerprint() {
    let before = fixture("rustybar-browser-minified.json");
    let mut after = before.clone();
    for frame in after
        .exception
        .iter_mut()
        .flat_map(|list| list.values.iter_mut())
        .filter_map(|value| value.stacktrace.as_mut())
        .flat_map(|stacktrace| stacktrace.frames.iter_mut())
    {
        for path in [&mut frame.filename, &mut frame.abs_path].into_iter().flatten() {
            *path = path
                .replace("-3f9c2a1b.js", "-77aa01ff.js")
                .replace("-9c8b7a6d.js", "-0b1c2d3e.js");
        }
    }
    assert_ne!(before, after);
    let (before, after) = (group(&before), group(&after));
    assert_eq!(before.fingerprint, after.fingerprint);
    assert_eq!(before.secondary_hash, after.secondary_hash);
    assert!(before.bridge.is_none());
    assert!(group(&fixture("rollbar-js-trace-telemetry.json")).bridge.is_none());
}

/// The PHP fixtures that a rollbar-php event or a v1 event made have a bridge. The others have
/// none. `grouping_golden.rs` pins their fingerprints, which the bridge does not change.
#[test]
fn only_the_php_fixtures_of_rollbar_php_and_v1_have_a_bridge() {
    let with_bridge = [
        "rustybar-batch-queue-1.json",
        "rustybar-batch-queue-2.json",
        "rustybar-laravel-request.json",
        "rustybar-message.json",
        "rustybar-php-exception-chain.json",
    ];
    let mut names: Vec<String> = fs::read_dir(events_folder())
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| path.extension().is_some_and(|extension| extension == "json"))
        .map(|path| path.file_name().unwrap().to_string_lossy().into_owned())
        .collect();
    names.sort();
    for name in names {
        let grouping = group(&fixture(&name));
        assert_eq!(
            grouping.bridge.is_some(),
            with_bridge.contains(&name.as_str()),
            "{name}"
        );
    }
}
