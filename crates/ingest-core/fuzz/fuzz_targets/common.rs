//! The helpers of the fuzz targets.

use ingest_core::grouping::{self, Version};
use ingest_core::model::{Endpoint, Event};
use ingest_core::normalize::Received;
use ingest_core::scrub::Scrubber;
use ingest_core::{time, trim};

/// The facts of a request, as the HTTP handler gives them.
pub fn received(endpoint: Endpoint) -> Received {
    Received {
        event_id: "7c9e6679-7425-44de-944b-e07fc1f90ae7".into(),
        received_at: time::parse_text("2026-12-11T10:00:01Z").expect("a valid time"),
        client_ip: Some("203.0.113.9".into()),
        endpoint,
    }
}

/// The CPU work of the worker after the normalization: the scrubber, the
/// trim and the grouping. The scrubber must accept each normalized event.
#[allow(dead_code, reason = "the scrub target uses only `received`")]
pub fn worker(event: Event) {
    let mut event = Scrubber::defaults()
        .scrub(event)
        .expect("the scrubber accepts a normalized event");
    if trim::fit(&mut event) {
        assert!(trim::size(&event) <= ingest_core::limits::MAX_EVENT_BYTES);
    }
    let grouping = grouping::group(&event, Version::Two);
    assert_eq!(grouping.fingerprint.len(), 64);
    // The worker writes the timestamp as `occurred_at`.
    assert!(time::parse_text(&event.timestamp).is_some(), "{}", event.timestamp);
}
