//! The time readers on any text and any JSON value.

#![no_main]

use ingest_core::time;
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    if let Ok(text) = std::str::from_utf8(data) {
        for value in [
            time::parse_text(text),
            time::parse_value(&serde_json::Value::from(text)),
        ]
        .into_iter()
        .flatten()
        {
            // A time that the readers accept is a valid RFC 3339 time.
            let model = time::to_model(&value);
            assert_eq!(time::parse_text(&model), Some(value), "{model}");
        }
    }
    if let Ok(value) = serde_json::from_slice::<serde_json::Value>(data) {
        let _ = time::parse_value(&value);
    }
});
