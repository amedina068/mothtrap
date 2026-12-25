//! The default PII rules against the cases that the server and the Mothtrap SDKs share
//! (`tests/fixtures/scrub/filter-cases.json`). Each case has a place in the event, an input and the
//! expected output. `route` is the template of the route, and `hide_emails` is the switch of the
//! project.

#![expect(clippy::unwrap_used, reason = "the test helpers stop the test on the first failure")]

use std::fs;
use std::path::Path;

use ingest_core::finish::finish;
use ingest_core::grouping::Old;
use ingest_core::model::Event;
use ingest_core::scrub::Scrubber;
use serde::Deserialize;
use serde_json::{Value, json};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Case {
    name: String,
    place: String,
    input: Value,
    expected: Value,
    #[serde(default)]
    hide_emails: bool,
    route: Option<String>,
}

fn event(fields: &Value) -> Event {
    let mut event = json!({
        "event_id": "f0e1d2c3-b4a5-4968-8776-655443322110",
        "timestamp": "2026-12-24T10:40:00.000000Z",
        "received_at": "2026-12-24T10:40:00.120000Z",
        "platform": "php",
        "level": "error",
        "source": {"protocol": "rustybar", "endpoint": "batch"},
    });
    for (key, value) in fields.as_object().unwrap() {
        event[key] = value.clone();
    }
    serde_json::from_value(event).unwrap()
}

/// The fields of an event with the input, and the JSON pointer of the output.
fn fields(case: &Case) -> (Value, &'static str) {
    let input = &case.input;
    match case.place.as_str() {
        "context" => (json!({"contexts": {"app": input}}), "/contexts/app"),
        "extra" => (json!({"extra": input}), "/extra"),
        "tags" => (json!({"tags": input}), "/tags"),
        "breadcrumb" => (
            json!({"breadcrumbs": [{"timestamp": "2026-12-24T10:39:59.000000Z", "level": "info", "type": "http", "data": input}]}),
            "/breadcrumbs/0/data",
        ),
        "frame_vars" => (
            json!({"exception": {"values": [{"type": "E", "stacktrace": {"frames": [{"in_app": true, "vars": input}]}}]}}),
            "/exception/values/0/stacktrace/frames/0/vars",
        ),
        "request.query" => (json!({"request": {"query_string": input}}), "/request/query_string"),
        "request.data" => (json!({"request": {"data": input}}), "/request/data"),
        "request.headers" => (json!({"request": {"headers": input}}), "/request/headers"),
        "url" => (
            json!({"request": {"url": input}, "transaction": case.route.as_ref().map(|route| format!("GET {route}"))}),
            "/request/url",
        ),
        "message" => (json!({"message": {"formatted": input}}), "/message/formatted"),
        "user.data" => (json!({"user": {"data": input}}), "/user/data"),
        "transaction" => (json!({"transaction": input}), "/transaction"),
        "logger" => (json!({"logger": input}), "/logger"),
        "server_name" => (json!({"server_name": input}), "/server_name"),
        "exception.type" => (
            json!({"exception": {"values": [{"type": input}]}}),
            "/exception/values/0/type",
        ),
        "breadcrumb.category" => (
            json!({"breadcrumbs": [{"timestamp": "2026-12-24T10:39:59.000000Z", "level": "info", "type": "http", "category": input}]}),
            "/breadcrumbs/0/category",
        ),
        place => unreachable!("no place {place}"),
    }
}

#[test]
fn the_shared_cases() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/scrub/filter-cases.json");
    let cases: Vec<Case> = serde_json::from_str(&fs::read_to_string(path).unwrap()).unwrap();
    let mut wrong = Vec::new();
    for case in &cases {
        let (fields, output) = fields(case);
        let scrubber = Scrubber::defaults().with_hidden_emails(case.hide_emails);
        let scrubbed = scrubber.scrub(event(&fields)).unwrap();
        let actual = serde_json::to_value(scrubbed).unwrap();
        let actual = actual.pointer(output).cloned().unwrap_or(Value::Null);
        if actual != case.expected {
            wrong.push(format!(
                "{}: {}\n   expected {}\n   actual   {actual}",
                case.place, case.name, case.expected
            ));
        }
    }
    assert!(cases.len() > 220, "{} cases", cases.len());
    assert!(
        wrong.is_empty(),
        "{} of {} cases\n{}",
        wrong.len(),
        cases.len(),
        wrong.join("\n")
    );
}

/// v0.10.0 filtered these texts before the hash. The issues of the projects have the hashes of the
/// filtered texts, so the new text in the event must not change them.
#[test]
fn a_text_that_stays_now_keeps_the_hashes_of_v0_10_0() {
    let hashes = |text: &str, hide: bool| {
        let scrubber = Scrubber::defaults().with_hidden_emails(hide);
        [
            json!({"message": {"formatted": text}}),
            json!({"message": {"formatted": "x", "message": text}}),
            json!({"exception": {"values": [{"type": "E", "value": text}]}}),
        ]
        .map(|fields| {
            // An event that passes the scrubber two times keeps its hashes.
            let once = scrubber.scrub(event(&fields)).unwrap();
            let (event, grouping) = finish(once, &scrubber).unwrap();
            (grouping.fingerprint, grouping.secondary_hash, Old::new(event).hashes())
        })
    };
    for (text, filtered) in [
        ("No account for ana@example.com", "No account for [Filtered]"),
        ("No account for eva@example.org", "No account for [Filtered]"),
        ("GET /u/ana%40example.com", "GET /u/[Filtered]"),
        ("payment failed: code=card_declined", "payment failed: code=[Filtered]"),
        (r#"{"key":"s3/a.csv"}"#, r#"{"key":"[Filtered]"}"#),
        (r#"{"auth_provider":"google"}"#, r#"{"auth_provider":"[Filtered]"}"#),
        ("order 9999999999999995", "order [Filtered]"),
    ] {
        for hide in [false, true] {
            assert_eq!(hashes(text, hide), hashes(filtered, hide), "{text}");
        }
    }
}

/// With the switch, the event does not show an address in the type of an exception. The hash still
/// reads the type that the app sent.
#[test]
fn an_address_in_a_name_does_not_change_the_hashes() {
    let frames = json!({"frames": [{"in_app": true, "function": "a", "filename": "a.php"}]});
    for exception in [
        json!({"type": "No ana@example.com", "value": "x"}),
        json!({"type": "No ana@example.com", "value": "x", "stacktrace": frames}),
    ] {
        let fields = json!({"exception": {"values": [exception]}, "transaction": "GET /ana@example.com"});
        let hashes = |scrubber: &Scrubber| {
            let once = scrubber.scrub(event(&fields)).unwrap();
            let (event, grouping) = finish(once, scrubber).unwrap();
            let shown = serde_json::to_string(&event).unwrap();
            let shows = shown.contains("ana@example.com") || grouping.title.contains("ana@example.com");
            (
                shows,
                [
                    Some(grouping.fingerprint),
                    grouping.secondary_hash,
                    Some(format!("{:?}", Old::new(event).hashes())),
                ],
            )
        };
        let (shows, plain) = hashes(&Scrubber::defaults());
        assert!(shows);
        let (shows, hidden) = hashes(&Scrubber::defaults().with_hidden_emails(true));
        assert!(!shows);
        assert_eq!(plain, hidden);
    }
}
