//! `grouping::plain_closures` on any text.

#![no_main]

use ingest_core::grouping::plain_closures;
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    if let Ok(name) = std::str::from_utf8(data) {
        let plain = plain_closures(name);
        assert!(!plain.contains("{closure:"), "{name} -> {plain}");
        // A second pass changes nothing.
        assert_eq!(plain_closures(&plain), plain);
    }
});
