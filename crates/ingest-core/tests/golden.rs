//! The stored-event fixtures of `tests/fixtures/events` and the default PII
//! rules. `protocol_v1.rs` has the golden pairs of the protocol v1.

use std::fs;
use std::path::{Path, PathBuf};

use ingest_core::scrub::Scrubber;
use serde_json::Value;

fn fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures")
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
