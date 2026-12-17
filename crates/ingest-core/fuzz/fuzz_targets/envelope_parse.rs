//! `envelope::parse` on any bytes.

#![no_main]

use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    if let Ok(envelope) = ingest_core::envelope::parse(data) {
        assert!(!envelope.items.is_empty());
        for item in &envelope.items {
            let _ = item.ty();
        }
    }
});
