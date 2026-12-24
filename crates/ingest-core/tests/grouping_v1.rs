//! Version 1 of the grouping never changes: the issues of the existing projects have its hashes.
//! `tests/fixtures/grouping/version-1.json` has the hashes that `main` at 620b7c35 gave, before the
//! server had version 2. If this test fails, the change is wrong, not the file.

#![expect(
    clippy::expect_used,
    clippy::indexing_slicing,
    reason = "the test helpers stop the test on the first failure"
)]

mod support;

use std::fmt::Write as _;
use std::sync::LazyLock;

use ingest_core::finish::finish;
use ingest_core::grouping::Version;
use ingest_core::scrub::Scrubber;
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};
use support::{Builds, FILES, Random, event, fixtures, random_event, sent};

/// The number of random events behind each random hash of the file.
const RANDOM_EVENTS: usize = 2_000;

static SCRUBBER: LazyLock<Scrubber> = LazyLock::new(|| Scrubber::new(true, None));

fn hashes(data: &Value, sdk: &Value, builds: Option<&Builds>) -> Value {
    let event = event(data, sdk, builds).expect("the event has a valid form");
    let (_, grouping) = finish(event, &SCRUBBER, Version::One).expect("the event has a row");
    json!([grouping.fingerprint, grouping.secondary_hash])
}

/// The version 1 hashes of all the events that this computer can make.
fn computed() -> Value {
    let builds = Builds::load();
    let mut all = Map::new();
    for file in FILES {
        let events = sent(file);
        let rows = |builds: Option<&Builds>| {
            events
                .iter()
                .map(|sent| hashes(&sent.data, &sent.sdk, builds))
                .collect()
        };
        all.insert(file.into(), Value::Array(rows(None)));
        if file == "browser" {
            all.insert("browser with maps".into(), Value::Array(rows(Some(&builds))));
        }
    }
    all.insert("raw".into(), Value::Object(raw_hashes()));
    for (seed, maps) in [(1, None), (2, Some(&builds))] {
        let mut random = Random::new(seed);
        let mut text = String::new();
        for _ in 0..RANDOM_EVENTS {
            let data = random_event(&mut random);
            writeln!(text, "{}", hashes(&data, &json!({ "name": "test" }), maps)).expect("a line");
        }
        let digest = Sha256::digest(text.as_bytes());
        let hex = digest
            .iter()
            .fold(String::new(), |hex, byte| hex + &format!("{byte:02x}"));
        all.insert(format!("random {seed}"), hex.into());
    }
    Value::Object(all)
}

/// The events of the batches of `tests/fixtures/raw`.
fn raw_hashes() -> Map<String, Value> {
    let mut rows = Map::new();
    let mut names: Vec<_> = std::fs::read_dir(fixtures("raw"))
        .expect("the raw batches")
        .map(|entry| entry.expect("a batch").file_name().to_string_lossy().into_owned())
        .filter(|name| name != "pairs-v1.json")
        .collect();
    names.sort();
    for name in names {
        let text = std::fs::read_to_string(fixtures("raw").join(&name)).expect("a batch");
        let batch: Value = serde_json::from_str(&text).expect("a batch");
        let items = batch["items"].as_array().cloned().unwrap_or_default();
        let events = items.iter().filter(|item| item["type"] == "event");
        rows.insert(
            name,
            events.map(|item| hashes(&item["data"], &batch["sdk"], None)).collect(),
        );
    }
    rows
}

#[test]
fn version_1_gives_the_hashes_of_main() {
    let path = fixtures("grouping/version-1.json");
    let stored: Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap_or_default()).unwrap_or_default();
    let computed = computed();
    if std::env::var_os("GROUPING_V1_FROM_MAIN").is_some() {
        std::fs::write(&path, serde_json::to_string_pretty(&computed).expect("JSON") + "\n").expect("a file");
        return;
    }
    for (name, hashes) in computed.as_object().expect("the computed hashes") {
        assert_eq!(&stored[name], hashes, "{name}");
    }
}
