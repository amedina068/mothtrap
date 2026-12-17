//! The Sentry normalization, then the scrubber, the trim and the grouping.

#![no_main]

use ingest_core::model::Endpoint;
use ingest_core::normalize::sentry;
use libfuzzer_sys::fuzz_target;

#[path = "common.rs"]
mod common;

fuzz_target!(|data: &[u8]| {
    let Ok(raw) = serde_json::from_slice::<serde_json::Value>(data) else {
        return;
    };
    if let Ok(event) = sentry::normalize(&raw, &common::received(Endpoint::Envelope)) {
        common::worker(event);
    }
});
