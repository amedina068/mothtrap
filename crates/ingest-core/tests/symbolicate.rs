//! The source maps of JavaScript frames, with the fixture bundle of `tests/fixtures/source-maps`.
//! `stack.txt` in that folder has the stack that Node gave for the bundle.

#![expect(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    reason = "the test helpers stop the test on the first failure"
)]

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use ingest_core::grouping::{self, Version};
use ingest_core::model::{Event, Frame};
use ingest_core::symbolicate::{self, Maps, NoMaps, SourceMap};
use serde_json::{Value, json};

const URL: &str = "https://shop.example.com/build/assets/app-3f9c2a1b.js";
const DEBUG_ID: &str = "8b0f2c1d-3e4f-45a6-b7c8-d9e0f1a2b3c4";

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures/source-maps")
        .join(name)
}

fn map() -> Arc<SourceMap> {
    let bytes = std::fs::read(fixture("dist/app-3f9c2a1b.js.map")).expect("the fixture map");
    Arc::new(symbolicate::parse(&bytes).expect("the fixture map parses"))
}

/// The maps by name, as the worker finds them: the candidates of the URL, best first.
struct ByName(HashMap<String, Arc<SourceMap>>);

impl Maps for ByName {
    fn map_for(&mut self, url: &str, _debug_id: Option<&str>) -> Option<Arc<SourceMap>> {
        symbolicate::candidates(url)
            .iter()
            .find_map(|name| self.0.get(name).cloned())
    }
}

/// The maps by debug id only.
struct ByDebugId(Arc<SourceMap>);

impl Maps for ByDebugId {
    fn map_for(&mut self, _url: &str, debug_id: Option<&str>) -> Option<Arc<SourceMap>> {
        (debug_id == Some(DEBUG_ID)).then(|| Arc::clone(&self.0))
    }
}

/// The event of the stack of `stack.txt` in the model, oldest frame first, on the URL of the shop.
fn js_event(extra: Value) -> Event {
    let frame = |function: Option<&str>, column: u64| {
        let mut frame = json!({ "abs_path": URL, "filename": URL, "lineno": 1, "colno": column, "in_app": true });
        if let Some(function) = function {
            frame["function"] = json!(function);
        }
        frame
    };
    let mut raw = json!({
        "event_id": "f0e1d2c3-b4a5-4968-8776-655443322110",
        "timestamp": "2026-12-18T10:00:00.000000Z",
        "received_at": "2026-12-18T10:00:00.000000Z",
        "platform": "javascript",
        "level": "error",
        "release": "shop@1.4.0",
        "exception": { "values": [{
            "type": "Error",
            "value": "Card declined for order 7",
            "stacktrace": { "frames": [
                frame(None, 236),
                frame(None, 213),
                frame(Some("n"), 161),
                frame(Some("t"), 127),
                { "function": "Array.map", "filename": "<anonymous>", "in_app": false },
                frame(None, 134),
                frame(Some("e"), 48),
            ] }
        }] },
        "source": { "protocol": "rustybar", "endpoint": "batch" }
    });
    if let (Value::Object(raw), Value::Object(extra)) = (&mut raw, extra) {
        raw.extend(extra);
    }
    serde_json::from_value(raw).expect("a valid event of the model")
}

fn frames(event: &Event) -> &[Frame] {
    &event.exception.as_ref().unwrap().values[0]
        .stacktrace
        .as_ref()
        .unwrap()
        .frames
}

#[test]
fn a_map_found_by_the_tilde_name_gives_the_original_frames() {
    let mut event = js_event(json!({}));
    let mut maps = ByName(HashMap::from([("~/build/assets/app-3f9c2a1b.js".to_owned(), map())]));

    let changed = symbolicate::symbolicate(&mut event, &mut maps);

    assert_eq!(
        changed, 5,
        "the wrapper of the bundle and the native frame have no mapping"
    );
    let frames = frames(&event);
    let top = &frames[6];
    assert_eq!(top.filename.as_deref(), Some("src/checkout.js"));
    assert_eq!(top.abs_path.as_deref(), Some(URL), "the bundle URL stays in abs_path");
    assert_eq!(
        top.function.as_deref(),
        Some("chargeCard"),
        "the name at the call site of the caller"
    );
    assert_eq!(top.lineno, Some(3));
    assert_eq!(top.module.as_deref(), Some("src/checkout.js"));
    assert!(top.in_app);
    assert_eq!(
        top.context_line.as_deref(),
        Some("        throw new Error(`Card declined for order ${order.id}`);")
    );
    assert_eq!(top.pre_context.as_ref().unwrap().len(), 2);
    assert_eq!(top.post_context.as_ref().unwrap()[0], "    }");

    assert_eq!(frames[3].function.as_deref(), Some("totals"));
    assert_eq!(frames[3].filename.as_deref(), Some("src/checkout.js"));
    assert_eq!(frames[3].lineno, Some(9));
    assert_eq!(frames[2].function.as_deref(), Some("submitOrders"));
    assert_eq!(frames[2].filename.as_deref(), Some("src/app.js"));
    assert_eq!(frames[2].lineno, Some(4));
    assert_eq!(
        frames[4].function.as_deref(),
        Some("Array.map"),
        "a native frame does not change"
    );
    assert_eq!(frames[0].lineno, Some(1), "the wrapper of the bundle has no mapping");
    assert_eq!(
        frames[0].module.as_deref(),
        Some("build/assets/app.js"),
        "a bundle frame with no mapping gets the module of its URL with no hash"
    );

    let raw = event.exception.as_ref().unwrap().values[0]
        .raw_stacktrace
        .as_ref()
        .unwrap();
    assert_eq!(raw.frames.len(), 7);
    assert_eq!(raw.frames[6].function.as_deref(), Some("e"));
    assert_eq!(raw.frames[6].colno, Some(48));
    assert_eq!(raw.frames[6].abs_path.as_deref(), Some(URL));
    assert!(
        raw.frames[6].context_line.is_none(),
        "a raw frame keeps only the position"
    );
}

#[test]
fn a_map_found_by_the_debug_id_of_debug_meta_gives_the_same_frames() {
    let images =
        json!({ "debug_meta": { "images": [{ "type": "sourcemap", "code_file": URL, "debug_id": DEBUG_ID }] } });
    let mut event = js_event(images);

    assert_eq!(symbolicate::symbolicate(&mut event, &mut ByDebugId(map())), 5);
    assert_eq!(frames(&event)[6].function.as_deref(), Some("chargeCard"));
}

#[test]
fn with_no_map_the_frames_stay_minified() {
    let mut event = js_event(json!({}));
    let before = event.clone();

    assert_eq!(symbolicate::symbolicate(&mut event, &mut NoMaps), 0);
    assert_eq!(event, before);
    assert!(event.exception.as_ref().unwrap().values[0].raw_stacktrace.is_none());
}

#[test]
fn the_grouping_of_symbolicated_events_is_the_same_across_bundle_names() {
    let mut first = js_event(json!({}));
    let mut second = js_event(json!({}));
    let other_url = "https://shop.example.com/build/assets/app-77aa00ff.js";
    for frame in &mut second.exception.as_mut().unwrap().values[0]
        .stacktrace
        .as_mut()
        .unwrap()
        .frames
    {
        if frame.abs_path.is_some() {
            frame.abs_path = Some(other_url.to_owned());
            frame.filename = Some(other_url.to_owned());
        }
    }
    let map = map();
    symbolicate::symbolicate(
        &mut first,
        &mut ByName(HashMap::from([(
            "~/build/assets/app-3f9c2a1b.js".to_owned(),
            Arc::clone(&map),
        )])),
    );
    symbolicate::symbolicate(
        &mut second,
        &mut ByName(HashMap::from([("~/build/assets/app-77aa00ff.js".to_owned(), map)])),
    );

    assert_eq!(
        grouping::hashes(&first, Version::One),
        grouping::hashes(&second, Version::One)
    );
}

/// A map can have no original source, and a source with all its code on one line opens no scope. Then
/// the name in the bundle tells the function, but only when a person wrote it.
#[test]
fn a_name_that_a_person_wrote_counts_when_the_source_gives_no_scope() {
    let one_line = "class UsersService { findProfile() { query(); } findInvoices() { query(); } }";
    let hash = |source: Option<&str>, function: &str| {
        let mut builder = sourcemap::SourceMapBuilder::new(None);
        builder.add(0, 0, 0, 0, Some("src/users.js"), None, false);
        builder.set_source_contents(0, source);
        let mut bytes = Vec::new();
        builder.into_sourcemap().to_writer(&mut bytes).unwrap();
        let map = Arc::new(symbolicate::parse(&bytes).unwrap());

        let mut event = js_event(json!({ "exception": { "values": [{
            "type": "Error",
            "value": "No row",
            "stacktrace": { "frames": [
                { "abs_path": URL, "filename": URL, "lineno": 1, "colno": 1, "in_app": true, "function": function },
            ] },
        }] } }));
        let mut maps = ByName(HashMap::from([("~/build/assets/app-3f9c2a1b.js".to_owned(), map)]));
        assert_eq!(symbolicate::symbolicate(&mut event, &mut maps), 1);
        grouping::group(&event).fingerprint
    };
    for source in [None, Some(one_line)] {
        let [profile, invoices] =
            ["UsersService.findProfile", "UsersService.findInvoices"].map(|name| hash(source, name));
        assert_ne!(profile, invoices, "{source:?}");
        assert_eq!(hash(source, "t"), hash(source, "nt"), "{source:?}");
    }
    assert_eq!(hash(Some(one_line), "e.abc"), hash(Some(one_line), "xyz"));
}

#[test]
fn a_frame_on_a_line_with_no_mapping_stays_minified() {
    let mut event = js_event(json!({}));
    for frame in &mut event.exception.as_mut().unwrap().values[0]
        .stacktrace
        .as_mut()
        .unwrap()
        .frames
    {
        if frame.abs_path.is_some() {
            frame.lineno = Some(9);
        }
    }
    let mut maps = ByName(HashMap::from([(URL.to_owned(), map())]));

    assert_eq!(symbolicate::symbolicate(&mut event, &mut maps), 0);
}

/// The worker reads a limited size of maps for one event. The other frames stay as the event sent them, and
/// the stored event says so.
#[test]
fn a_frame_over_the_limit_of_the_event_says_that_its_map_was_not_read() {
    /// The map of the bundle for the first lookups, then no map because of the limit.
    struct Limited(Arc<SourceMap>, usize);
    impl Maps for Limited {
        fn map_for(&mut self, _url: &str, _debug_id: Option<&str>) -> Option<Arc<SourceMap>> {
            self.1 = self.1.checked_sub(1)?;
            Some(Arc::clone(&self.0))
        }

        fn over_limit(&self) -> bool {
            self.1 == 0
        }
    }

    let mut event = js_event(json!({}));
    let sent = event.clone();
    assert_eq!(symbolicate::symbolicate(&mut event, &mut Limited(map(), 2)), 2);

    let skipped: Vec<bool> = frames(&event).iter().map(|frame| frame.source_map_skipped).collect();
    assert_eq!(
        skipped,
        [true, true, true, true, false, false, false],
        "the newest frames come first, and a native frame has no map"
    );
    assert_eq!(frames(&event)[3].function, frames(&sent)[3].function);
    assert_eq!(frames(&event)[3].colno, frames(&sent)[3].colno);

    // The limit of the first map of the stack trace: no frame changes, and the mark stays.
    let mut event = js_event(json!({}));
    assert_eq!(symbolicate::symbolicate(&mut event, &mut Limited(map(), 0)), 0);
    let stored = serde_json::to_value(&event).unwrap();
    let stored = &stored["exception"]["values"][0]["stacktrace"]["frames"];
    assert_eq!(stored[6]["source_map_skipped"], true);
    assert_eq!(
        stored[4].get("source_map_skipped"),
        None,
        "a frame with no skipped map has no field"
    );
}

/// A map with the name `~/app.js` serves each host. A visitor can send one frame for each host, and
/// each frame has the scope with one read of the source.
#[test]
fn the_frames_of_2500_hosts_read_the_source_one_time() {
    struct EachHost(Arc<SourceMap>);
    impl Maps for EachHost {
        fn map_for(&mut self, _url: &str, _debug_id: Option<&str>) -> Option<Arc<SourceMap>> {
            Some(Arc::clone(&self.0))
        }
    }
    // One read of this source needs more than a tenth of the work of an event.
    let source = format!("function pay() {{\n{}  boom();\n}}\n", "  a();\n".repeat(9_000));
    let map = json!({
        "version": 3, "sources": ["pay.ts"], "sourcesContent": [source], "names": [], "mappings": "AAyyRA",
    });
    let map = Arc::new(symbolicate::parse(map.to_string().as_bytes()).unwrap());
    let line = map.lookup_token(0, 0).unwrap().get_src_line();
    assert_eq!(source.lines().nth(line as usize), Some("  boom();"), "line {line}");

    let mut event = js_event(json!({}));
    let stack = event.exception.as_mut().unwrap().values[0].stacktrace.as_mut().unwrap();
    let frame = stack.frames[6].clone();
    stack.frames = (0..2_500)
        .map(|host| Frame {
            abs_path: Some(format!("https://h{host}.test/app.js")),
            lineno: Some(1),
            colno: Some(1),
            ..frame.clone()
        })
        .collect();

    assert_eq!(symbolicate::symbolicate(&mut event, &mut EachHost(map)), 2_500);
    for frame in frames(&event) {
        assert_eq!(frame.notes.scope.as_ref().unwrap().parts, ["pay"]);
    }
}

/// The parse of a map of about 5 MB and 100 lookups. Run it with
/// `cargo test -p ingest-core --release --test symbolicate -- --ignored --nocapture`.
#[test]
#[ignore = "a measurement, not a check"]
#[expect(clippy::print_stdout, reason = "the measurement prints its numbers")]
fn measure_a_5_mb_map() {
    use std::fmt::Write as _;
    use std::time::Instant;

    let lines: u32 = 72_000;
    let mut source = String::new();
    for line in 0..lines {
        writeln!(
            source,
            "export function handler{line}(order) {{ return order.total * {line}; }}"
        )
        .unwrap();
    }
    let mappings = format!("AAAA{}", ";AACA".repeat(lines as usize - 1));
    let bytes = serde_json::to_vec(&json!({
        "version": 3, "sources": ["big.ts"], "sourcesContent": [source], "names": [], "mappings": mappings,
    }))
    .unwrap();

    let started = Instant::now();
    let map = Arc::new(symbolicate::parse(&bytes).unwrap());
    let parsed = started.elapsed();
    let started = Instant::now();
    let images =
        json!({ "debug_meta": { "images": [{ "type": "sourcemap", "code_file": URL, "debug_id": DEBUG_ID }] } });
    let mut changed = 0;
    for index in 0..100 {
        let mut event = js_event(images.clone());
        let stack = event.exception.as_mut().unwrap().values[0].stacktrace.as_mut().unwrap();
        stack.frames = vec![stack.frames[6].clone()];
        stack.frames[0].lineno = Some(1000 + index * 700);
        changed += symbolicate::symbolicate(&mut event, &mut ByDebugId(Arc::clone(&map)));
    }
    let applied = started.elapsed();
    assert_eq!(changed, 100);

    println!(
        "map of {} bytes: parse {} ms, 100 events {} ms",
        bytes.len(),
        parsed.as_millis(),
        applied.as_millis()
    );
}
