//! `Scrubber::scrub` with project rules. The first line of the input is the
//! JSON of `projects.scrub_rules`, and the rest is the `data` of a v1 event item.

#![no_main]

use ingest_core::model::Endpoint;
use ingest_core::normalize::mothtrap::{self, Batch};
use ingest_core::scrub::Scrubber;
use libfuzzer_sys::fuzz_target;

#[path = "common.rs"]
mod common;

fuzz_target!(|data: &[u8]| {
    let split = data.iter().position(|byte| *byte == b'\n').unwrap_or(data.len());
    let (rules, event) = data.split_at(split);
    let rules = serde_json::from_slice::<serde_json::Value>(rules).ok();
    let Ok(raw) = serde_json::from_slice::<serde_json::Value>(event.get(1..).unwrap_or_default()) else {
        return;
    };
    let Ok(event) = mothtrap::normalize(&raw, &Batch::default(), &common::received(Endpoint::Batch)) else {
        return;
    };
    let scrubber = Scrubber::new(true, rules.as_ref());
    let once = scrubber.scrub(event).expect("the scrubber accepts a normalized event");
    let twice = scrubber
        .scrub(once.clone())
        .expect("the scrubber accepts its own output");
    // A project pattern can match `[Filtered]` itself, so only the key
    // rules are idempotent.
    let patterns = rules
        .as_ref()
        .is_some_and(|rules| rules.to_string().contains("pattern"));
    if !patterns {
        assert_eq!(once, twice, "the scrubber is idempotent");
    }
});
