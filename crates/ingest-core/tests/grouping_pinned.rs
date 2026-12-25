//! The hashes of a version of the grouping never change: the issues of the projects have them. If a
//! test here fails, the change is wrong, not the file. A change of the rules needs a new version.
//!
//! `tests/fixtures/grouping/pinned.jsonl` has its own events. Thus a new event of another test, or a
//! change of the random events, does not touch it. The hashes of version 1 are the hashes that
//! `main` at 620b7c35 gave, before the server had version 2.

#![expect(clippy::expect_used, reason = "the test helpers stop the test on the first failure")]

mod support;

use ingest_core::finish::finish;
use ingest_core::grouping::Old;
use ingest_core::scrub::Scrubber;
use serde::Deserialize;
use serde_json::Value;
use support::{Builds, event, fixtures};

/// The fingerprint and the secondary hash.
type Hashes = (String, Option<String>);

#[derive(Deserialize)]
struct Pinned {
    /// True when the event runs with the source maps of its release.
    maps: bool,
    sdk: Value,
    data: Value,
    version_1: Hashes,
    version_2: Hashes,
}

#[test]
fn the_two_versions_keep_their_hashes() {
    let builds = Builds::load();
    let scrubber = Scrubber::new(true, None);
    let text = std::fs::read_to_string(fixtures("grouping/pinned.jsonl")).expect("the pinned events");
    let mut count = 0;
    for (index, line) in text.lines().enumerate() {
        let pinned: Pinned = serde_json::from_str(line).expect("a pinned event");
        let maps = pinned.maps.then_some(&builds);
        let event = event(&pinned.data, &pinned.sdk, maps).expect("a valid event");
        let (event, grouping) = finish(event, &scrubber).expect("the event has a row");
        let line = index + 1;
        assert_eq!(Old::new(event).hashes(), pinned.version_1, "version 1, line {line}");
        let hashes = (grouping.fingerprint, grouping.secondary_hash);
        assert_eq!(hashes, pinned.version_2, "version 2, line {line}");
        count += 1;
    }
    assert!(count > 390, "{count} events");
}
