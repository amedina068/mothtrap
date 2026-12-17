//! The golden pairs of `tests/fixtures/raw/pairs.json`, without HTTP: each
//! raw file goes through the normalization and the default PII rules, and
//! the result must equal the expected event. The HTTP test of the
//! `rustybar-ingest` crate sends the same files through the routes and the
//! worker.

use std::fs;
use std::path::{Path, PathBuf};

use ingest_core::envelope;
use ingest_core::model::Endpoint;
use ingest_core::normalize::{self, Received};
use ingest_core::scrub::Scrubber;
use ingest_core::time;
use serde_json::Value;

fn fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures")
}

#[test]
fn each_raw_file_normalizes_to_the_expected_event() {
    let pairs: Value = serde_json::from_str(&fs::read_to_string(fixtures().join("raw/pairs.json")).unwrap()).unwrap();

    for pair in pairs["pairs"].as_array().unwrap() {
        let raw_name = pair["raw"].as_str().unwrap();
        let raw = fs::read(fixtures().join("raw").join(raw_name)).unwrap();
        let expected: Value = serde_json::from_str(
            &fs::read_to_string(fixtures().join("events").join(pair["expected"].as_str().unwrap())).unwrap(),
        )
        .unwrap();
        let received_at = time::parse_text(pair["received_at"].as_str().unwrap()).unwrap();
        let client_ip = pair["client_ip"].as_str().map(str::to_owned);

        let event = match pair["endpoint"].as_str().unwrap() {
            "envelope" => {
                let parsed = envelope::parse(&raw).unwrap();
                let item = parsed.items.iter().find(|i| i.ty() == "event").unwrap();
                let json: Value = serde_json::from_slice(item.payload).unwrap();
                let id = json["event_id"]
                    .as_str()
                    .or_else(|| parsed.header["event_id"].as_str())
                    .and_then(normalize::uuid)
                    .unwrap();
                normalize::sentry::normalize(
                    &json,
                    &Received {
                        event_id: id,
                        received_at,
                        client_ip,
                        endpoint: Endpoint::Envelope,
                    },
                )
                .unwrap()
            }
            "item" => {
                let json: Value = serde_json::from_slice(&raw).unwrap();
                let id = normalize::uuid(json["data"]["uuid"].as_str().unwrap()).unwrap();
                normalize::rollbar::normalize(
                    &json,
                    &Received {
                        event_id: id,
                        received_at,
                        client_ip,
                        endpoint: Endpoint::Item,
                    },
                )
                .unwrap()
            }
            other => panic!("unknown endpoint {other}"),
        };
        let event = Scrubber::defaults().scrub(event).unwrap();
        let actual = serde_json::to_value(&event).unwrap();

        assert_eq!(
            actual,
            expected,
            "{raw_name}\nactual:   {}\nexpected: {}",
            serde_json::to_string(&actual).unwrap(),
            serde_json::to_string(&expected).unwrap()
        );
    }
}

/// Each expected event is already scrubbed, so the default PII rules do not
/// change it. This also covers the events of the protocol v1, before their
/// normalizer maps each field.
#[test]
fn the_default_rules_do_not_change_an_expected_event() {
    let mut names: Vec<PathBuf> = fs::read_dir(fixtures().join("events"))
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| path.extension().is_some_and(|extension| extension == "json"))
        .collect();
    names.sort();
    assert_ne!(names.len(), 0);

    for path in names {
        let expected: Value = serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
        let event = serde_json::from_value(expected.clone()).unwrap();
        let actual = serde_json::to_value(Scrubber::defaults().scrub(event).unwrap()).unwrap();

        assert_eq!(actual, expected, "{}", path.display());
    }
}
