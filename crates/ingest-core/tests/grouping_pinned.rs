//! The hashes of a version of the grouping never change: the issues of the projects have them. If a
//! test here fails, the change is wrong, not the file. A change of the rules needs a new version.
//!
//! `tests/fixtures/grouping/pinned.jsonl` has its own events. Thus a new event of another test, or a
//! change of the random events, does not touch it. The hashes of version 1 are the hashes that
//! `main` at 620b7c35 gave, before the server had version 2. The last 25 events have a script or a page
//! at a URL. The tag v0.13.0 gave their hashes of version 1 and version 2, before the server had version 3.
//!
//! `pinned-rust-go.jsonl` has the events of Rust and Go. Version 2 got the rules of these platforms
//! before the first release of their SDKs. From now on, these hashes do not change.

#![expect(clippy::expect_used, reason = "the test helpers stop the test on the first failure")]

mod support;

use ingest_core::finish::finish;
use ingest_core::grouping::{Hashes, Old};
use ingest_core::scrub::Scrubber;
use serde::Deserialize;
use serde_json::Value;
use support::{Builds, event, fixtures};

#[derive(Deserialize)]
struct Pinned {
    /// True when the event runs with the source maps of its release.
    maps: bool,
    sdk: Value,
    data: Value,
    version_1: Hashes,
    version_2: Hashes,
    /// Only an event with a frame of an inline script has other hashes in version 3.
    version_3: Option<Hashes>,
}

/// The number of events in the file, and the number of events of inline scripts.
fn check(file: &str) -> (usize, usize) {
    let builds = Builds::load();
    let scrubber = Scrubber::new(true, None);
    let text = std::fs::read_to_string(fixtures("grouping").join(file)).expect("the pinned events");
    let (mut count, mut inline) = (0, 0);
    for (index, line) in text.lines().enumerate() {
        let pinned: Pinned = serde_json::from_str(line).expect("a pinned event");
        let maps = pinned.maps.then_some(&builds);
        let event = event(&pinned.data, &pinned.sdk, maps).expect("a valid event");
        let (event, grouping) = finish(event, &scrubber).expect("the event has a row");
        let line = index + 1;
        assert_eq!(Old::new(event).hashes(), pinned.version_1, "version 1, line {line}");
        let hashes = (grouping.fingerprint, grouping.secondary_hash);
        let (version_2, version_3) = match grouping.version_2 {
            Some(version_2) => (version_2, Some(hashes)),
            None => (hashes, None),
        };
        assert_eq!(version_2, pinned.version_2, "version 2, line {line}");
        assert_eq!(version_3, pinned.version_3, "version 3, line {line}");
        count += 1;
        inline += usize::from(version_3.is_some());
    }
    (count, inline)
}

#[test]
fn each_version_keeps_its_hashes() {
    let (count, inline) = check("pinned.jsonl");
    assert!(count > 487, "{count} events");
    assert_eq!(inline, 8, "the events of inline scripts");
}

#[test]
fn the_events_of_rust_and_go_keep_their_hashes() {
    assert_eq!(check("pinned-rust-go.jsonl"), (24, 0));
}
