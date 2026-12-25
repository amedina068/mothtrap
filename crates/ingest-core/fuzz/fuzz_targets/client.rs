//! The parser of the `User-Agent` header on any text.

#![no_main]

use ingest_core::client;
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let Ok(text) = std::str::from_utf8(data) else {
        return;
    };
    let client = client::parse(text);
    if let Some(device) = &client.device {
        // The device is a part of the text, so it has no character that the header did not have.
        assert!(text.contains(device.as_str()), "{device}");
        assert!(device.len() <= 40, "{device}");
    }
    for named in [&client.browser, &client.os].into_iter().flatten() {
        assert!(named.to_string().len() <= 60, "{named}");
    }
});
