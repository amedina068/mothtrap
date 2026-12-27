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

/// The two real builds of `vite/`. In `one`, the code that Vite puts around `import()` is in the file of
/// the page. In `two`, it is in its own file, and Vite makes no map for this file.
const PAGE_ONE: &str = "index-CaiVHSlR.js";
const PAGE_TWO: &str = "index-CfB-9daY.js";
const HELPER_TWO: &str = "preload-helper-Cz78mqem.js";
const CART: &str = "cart-DFBrzpRk.js";
/// The frames of `stacks.txt`, oldest first: the code of Vite, `openCart` and `total`.
const STACK_ONE: [(&str, u64); 3] = [(PAGE_ONE, 2417), (PAGE_ONE, 2469), (CART, 41)];
const STACK_TWO: [(&str, u64); 3] = [(HELPER_TWO, 2358), (PAGE_TWO, 194), (CART, 41)];

/// The build `broken`: a plugin changed `broken.js` and gave no map, so the map has no position for its
/// functions. A lookup then gives the token before them, and it has no source, as the code of Vite.
const BROKEN: &str = "broken-CAd71Ube.js";
const FIRST: (&str, u64) = (BROKEN, 2535);
const SECOND: (&str, u64) = (BROKEN, 2575);
/// `parsed` and `parsedAgain` call `read`, which has a source.
const READ: (&str, u64) = (BROKEN, 2350);
const PARSED: (&str, u64) = (BROKEN, 2608);
const PARSED_AGAIN: (&str, u64) = (BROKEN, 2651);
const STACK_BROKEN: [(&str, u64); 3] = [(BROKEN, 2435), (BROKEN, 2487), (CART, 41)];

/// The function names of `stacks.txt`. The other frames have no name.
const NAMES: [((&str, u64), &str); 6] = [
    ((CART, 41), "Module.e"),
    (FIRST, "first"),
    (SECOND, "second"),
    (READ, "a"),
    (PARSED, "parsed"),
    (PARSED_AGAIN, "parsedAgain"),
];

/// All the maps of the two builds, by the name of an upload.
fn vite_maps() -> ByName {
    let mut maps = HashMap::new();
    for build in ["one", "two", "broken", "vendor", "grown", "raw"] {
        for entry in std::fs::read_dir(fixture("vite").join(build)).expect("the build") {
            let path = entry.expect("a file").path();
            let name = path.file_name().unwrap().to_string_lossy().into_owned();
            if let Some(file) = name.strip_suffix(".map") {
                let map = symbolicate::parse(&std::fs::read(&path).expect("a map")).expect("a source map");
                maps.insert(format!("~/build/{file}"), Arc::new(map));
            }
        }
    }
    ByName(maps)
}

/// The frames of a stack, oldest first.
fn vite_frames(stack: &[(&str, u64)]) -> Vec<Value> {
    stack
        .iter()
        .map(|(file, column)| {
            let url = format!("https://shop.example.com/build/{file}");
            let mut frame = json!({ "abs_path": url, "filename": url, "lineno": 1, "colno": column, "in_app": true });
            if let Some((_, name)) = NAMES.iter().find(|(place, _)| *place == (*file, *column)) {
                frame["function"] = json!(name);
            }
            frame
        })
        .collect()
}

fn vite_event(message: &str, stack: &[(&str, u64)]) -> Event {
    js_event(json!({
        "transaction": "/cart",
        "exception": { "values": [
            { "type": "RangeError", "value": message, "stacktrace": { "frames": vite_frames(stack) } }
        ] },
    }))
}

fn symbolicated_vite_event(message: &str, stack: &[(&str, u64)]) -> Event {
    let mut event = vite_event(message, stack);
    symbolicate::symbolicate(&mut event, &mut vite_maps());
    event
}

#[test]
fn the_code_of_the_bundler_is_not_code_of_the_app() {
    for stack in [STACK_ONE, STACK_TWO, STACK_BROKEN] {
        let event = symbolicated_vite_event("The cart is empty", &stack);

        let frames = frames(&event);
        let in_app: Vec<bool> = frames.iter().map(|frame| frame.in_app).collect();
        assert_eq!(in_app, [false, true, true]);
        let url = format!("https://shop.example.com/build/{}", stack[0].0);
        assert_eq!(frames[0].filename.as_deref(), Some(url.as_str()), "the frame stays");
        assert_eq!(frames[0].colno, Some(stack[0].1));
        let page = frames[1].filename.as_deref();
        assert!(matches!(page, Some("src/main.js" | "src/open.js")), "{page:?}");
        assert_eq!(frames[2].filename.as_deref(), Some("src/cart.js"));
        assert_eq!(frames[2].lineno, Some(3));
        let raw = event.exception.as_ref().unwrap().values[0].raw_stacktrace.as_ref();
        assert!(
            raw.unwrap().frames[0].in_app,
            "the raw frame stays as the event sent it"
        );
    }
}

#[test]
fn an_error_stays_one_issue_when_the_code_of_the_bundler_moves_to_another_file() {
    let one = grouping::group(&symbolicated_vite_event("The cart is empty", &STACK_ONE));
    let two = grouping::group(&symbolicated_vite_event("The cart is empty", &STACK_TWO));

    assert_eq!(one.fingerprint, two.fingerprint);
    assert_eq!(one.culprit, two.culprit);
}

/// The hashes are from the code before this rule. The next event of an issue finds the issue by
/// the hash of all the frames, or by the hashes of version 1. In the last stack, the newest frame is the
/// code of the bundler. It has no name, so the old hash of all the frames has the message.
#[test]
fn an_event_finds_the_issue_that_has_the_code_of_the_bundler_in_its_hash() {
    let hashes: Vec<[String; 3]> = [&STACK_ONE[..], &STACK_TWO, &[STACK_TWO[1], STACK_TWO[0]]]
        .into_iter()
        .map(|stack| {
            let event = symbolicated_vite_event("The cart is empty", stack);
            let (fingerprint, secondary) = grouping::hashes(&event, Version::One);
            [
                grouping::hashes(&event, Version::Two).1.unwrap(),
                fingerprint,
                secondary.unwrap(),
            ]
        })
        .collect();

    assert_eq!(
        hashes,
        [
            [
                "888f3f86f8eccdfeb173ad5447e145335c87165e8c9afe40812d3964af220f6f",
                "1850539ad9f6019adac7fd8328da682f139621fed760cf1130f76a1e5bf0015b",
                "fce18ef0b93858f7629fd73d678e564d823accbe70b07a04d52b07442a17cb6f",
            ],
            [
                "cb8ff80852bc06b6944139d307ebbfa9ad2368f9ab6cb269b3c6f38200f9af67",
                "5563b37ba7fb53a3e0c1257972b4b1c39f13fa8a363616468ed4e072ee3bd352",
                "e6ab4eca4971a9583104a0ee3a5ad0acdad0aa73ddabe76bfa42d202ac9dffcb",
            ],
            [
                "94ca65f7f1086354510331bca15ecac90b2050c39fa8da5bc8111b0c51abb409",
                "07726ff52b792abdc178ad8b7841c9de8aa54ca99c3e8ccf65425e305c128817",
                "3a274ad5222865075fd9ece30d89fc9c44a1dbe38aa0f013b3e3c173077e5639",
            ],
        ]
    );
}

#[test]
fn an_error_with_only_code_of_the_bundler_has_its_type_and_its_message_in_the_hash() {
    let group = |message: &str, frame| grouping::group(&symbolicated_vite_event(message, &[frame]));
    let runtime = ("rolldown-runtime-Dl_DZoUm.js", 90);
    let one = group("Unable to preload CSS for /build/cart.css", STACK_TWO[0]);
    let two = group("Unable to preload CSS for /build/cart.css", runtime);
    let other = group("The network is down", STACK_TWO[0]);

    assert_eq!(one.fingerprint, two.fingerprint, "the file name has no part");
    assert_ne!(one.fingerprint, other.fingerprint, "two errors are two issues");
    assert_eq!(
        one.secondary_hash, None,
        "the frames say nothing, so they do not join two errors"
    );
    assert_eq!(one.culprit.as_deref(), Some("/cart"), "the file is not the culprit");
}

/// A map can have no position for a module of the app, and the lookup then gives a token with no source. So
/// a newer frame of the app with a source must show that the code is of the bundler. The hashes are from the
/// code before the rule.
#[test]
fn a_stack_with_no_newer_source_of_the_app_stays_as_before() {
    let of = |message: &str, stack: &[(&str, u64)]| {
        let event = symbolicated_vite_event(message, stack);
        let in_app = frames(&event).iter().all(|frame| frame.in_app);
        (in_app, grouping::hashes(&event, Version::Two).0)
    };
    let undefined = "Cannot read properties of undefined (reading 'value')";

    let hashes = [
        of(undefined, &[FIRST]),
        of(undefined, &[SECOND]),
        of("Unable to preload CSS for /build/cart.css", &[STACK_ONE[0]]),
        // The page is older than the frame with no source, so it proves nothing.
        of(
            "Unable to preload CSS for /build/cart.css",
            &[STACK_ONE[1], STACK_ONE[0]],
        ),
    ];

    assert_eq!(
        hashes,
        [
            "942d19ed140a377d19ad871deb05a21eded6b2e9f24387c84b7cf9bf30f1f7b1",
            "56a3d3fad24fe6b5ebe61ebbfa88a0f0edd050d9c693f38a482aca95e6f6e7dd",
            "816859e08a10a066b39107e69b0778c803ef4e410037f87c1fd42c2685fd26ee",
            "7d6ff452e45b65052fd9980cebc1811e6da3b56d0e14c624bff8fe6bdf681e30",
        ]
        .map(|hash| (true, hash.to_owned()))
    );
}

/// The code that Vite puts around `import()` has no function name. A function with a name is of the app,
/// also when it calls a function with a source.
#[test]
fn a_named_function_with_no_source_stays_code_of_the_app() {
    let group = |stack: &[(&str, u64)]| {
        let event = symbolicated_vite_event("Cannot read properties of undefined (reading 'value')", stack);
        assert_eq!(frames(&event)[1].filename.as_deref(), Some("src/read.js"));
        assert!(frames(&event)[0].in_app, "{stack:?}");
        grouping::group(&event).fingerprint
    };

    assert_ne!(group(&[PARSED, READ]), group(&[PARSED_AGAIN, READ]));
}

/// The frames of an async stack that wait are older than the code of the bundler. They change nothing.
#[test]
fn the_older_frames_of_an_async_stack_do_not_change_the_rule() {
    let stack = [STACK_ONE[1], STACK_ONE[0], STACK_ONE[1], STACK_ONE[2]];

    let event = symbolicated_vite_event("The cart is empty", &stack);

    let in_app: Vec<bool> = frames(&event).iter().map(|frame| frame.in_app).collect();
    assert_eq!(in_app, [true, false, true, true]);
}

/// A frame of one exception proves nothing for the stack of the other exception.
#[test]
fn each_exception_of_an_event_has_its_own_proof() {
    let mut event = vite_event("The cart is empty", &STACK_ONE);
    let values = &mut event.exception.as_mut().unwrap().values;
    let mut cause = values[0].clone();
    cause.stacktrace.as_mut().unwrap().frames.truncate(1);
    values.insert(0, cause);

    symbolicate::symbolicate(&mut event, &mut vite_maps());

    let in_app: Vec<Vec<bool>> = event
        .exception
        .as_ref()
        .unwrap()
        .values
        .iter()
        .map(|value| {
            let frames = &value.stacktrace.as_ref().unwrap().frames;
            frames.iter().map(|frame| frame.in_app).collect()
        })
        .collect();
    assert_eq!(in_app, [vec![true], vec![false, true, true]]);
}

/// The app can call a library from a module with no position in the map. If the library was a proof, the
/// event had no frame of the app, and the errors of two callers became one issue. The same applies to a file
/// that the server knows only by its name.
#[test]
fn a_newer_frame_of_a_library_or_of_a_bundler_file_is_no_proof() {
    let map = std::fs::read_to_string(fixture("vite/one").join(format!("{CART}.map"))).unwrap();
    let library = map.replace("../src/cart.js", "../node_modules/cart/index.js");
    assert_ne!(map, library);
    let mut maps = vite_maps();
    let library = Arc::new(symbolicate::parse(library.as_bytes()).unwrap());
    maps.0.insert(format!("~/build/{CART}"), library);
    let mut in_app = |stack: &[(&str, u64)]| {
        let mut event = vite_event("The cart is empty", stack);
        symbolicate::symbolicate(&mut event, &mut maps);
        frames(&event).iter().map(|frame| frame.in_app).collect::<Vec<_>>()
    };

    assert_eq!(in_app(&[STACK_ONE[0], STACK_ONE[2]]), [true, false]);
    assert_eq!(in_app(&[STACK_ONE[0], STACK_TWO[0]]), [true, false]);
    assert_eq!(in_app(&STACK_ONE), [false, true, false], "the page is a proof");
}

/// The maps of the builds, as the debug ids find them.
struct ByFile(ByName);

impl Maps for ByFile {
    fn map_for(&mut self, url: &str, debug_id: Option<&str>) -> Option<Arc<SourceMap>> {
        self.0.map_for(url, debug_id)
    }

    fn by_debug_id(&self) -> bool {
        true
    }
}

/// The event of a stack of `vite/stacks.txt`. A line has the form `at total (URL:1:41)`, `at URL:1:41` or
/// `total@URL:1:41`.
fn real_event(title: &str) -> Event {
    let text = std::fs::read_to_string(fixture("vite/stacks.txt")).unwrap();
    let (_, stack) = text.split_once(&format!("{title}: ")).expect("the stack");
    let lines = stack.lines().skip(1).take_while(|line| line.starts_with(' '));
    let mut stack: Vec<Value> = lines
        .map(|line| {
            let line = line.trim().trim_end_matches(')');
            let (name, place) = line.split_at(line.find("https://").expect("a URL"));
            let name = name.trim_start_matches("at ").trim_end_matches([' ', '(', '@']);
            let mut place = place.rsplitn(3, ':');
            let mut number = || place.next().unwrap().parse::<u64>().unwrap();
            let (column, line) = (number(), number());
            let url = place.next().unwrap();
            let mut frame =
                json!({ "abs_path": url, "filename": url, "lineno": line, "colno": column, "in_app": true });
            if !name.is_empty() {
                frame["function"] = json!(name);
            }
            frame
        })
        .collect();
    stack.reverse();
    js_event(json!({
        "exception": { "values": [
            { "type": "RangeError", "value": "The cart is empty", "stacktrace": { "frames": stack } }
        ] },
    }))
}

fn in_app(event: &Event) -> Vec<bool> {
    frames(event).iter().map(|frame| frame.in_app).collect()
}

/// In `vendor`, the code of Vite is before the first token of its line. In `grown`, the app has more code, so
/// the minifier gives other names, and a token with no source is before the code of Vite. In `raw`, the line
/// has no token. The map of a debug id is of exactly this file, so the three are the same code.
#[test]
fn with_a_debug_id_a_position_with_no_token_has_no_source() {
    // Firefox also gives the function that called `then`, and the function that called `import()`.
    let browsers = [
        ("chromium", vec![false, true, true]),
        ("firefox", vec![true, false, false, true, true]),
    ];
    for (browser, expected) in browsers {
        let mut fingerprints = Vec::new();
        for build in ["vendor", "grown", "raw"] {
            let mut event = real_event(&format!("{build}, {browser}"));
            symbolicate::symbolicate(&mut event, &mut ByFile(vite_maps()));

            assert_eq!(in_app(&event), expected, "{build}, {browser}");
            fingerprints.push(grouping::group(&event).fingerprint);
        }
        fingerprints.dedup();
        assert_eq!(fingerprints.len(), 1, "{browser}: one error is one issue");
    }
}

/// The map of a release can be of another build, so a position with no token stays as before.
#[test]
fn with_the_map_of_a_release_a_position_with_no_token_stays_code_of_the_app() {
    for title in ["vendor, chromium", "vendor, firefox", "raw, chromium", "raw, firefox"] {
        let mut event = real_event(title);
        symbolicate::symbolicate(&mut event, &mut vite_maps());

        assert!(in_app(&event).iter().all(|in_app| *in_app), "{title}");
    }
}

/// The hashes are from the code before the rule: the hash of all the frames, and the two hashes of
/// version 1.
#[test]
fn with_a_debug_id_an_event_finds_its_old_issue() {
    let hashes: Vec<[String; 3]> = ["vendor, chromium", "vendor, firefox", "raw, firefox"]
        .into_iter()
        .map(|title| {
            let mut event = real_event(title);
            symbolicate::symbolicate(&mut event, &mut ByFile(vite_maps()));
            let (fingerprint, secondary) = grouping::hashes(&event, Version::One);
            [
                grouping::hashes(&event, Version::Two).1.unwrap(),
                fingerprint,
                secondary.unwrap(),
            ]
        })
        .collect();

    assert_eq!(
        hashes,
        [
            [
                "be60ecf4bf31c6e747ba5bb7ca9856fd86fe9c37ab687a8ec652300bb7cd60de",
                "4948b60b2c4389f1fbac06d0611de707c29f9456e70f4d7184ca1e3244668aa7",
                "125d5d5d6a2bf5e90507d63eddd4fd6f3d92fc8dafc039c84c4ef723d8f9b069"
            ],
            [
                "8e6fcf3d423865a4c5b8b73ade7c19620979af970fbd5277036b1bff5f0e35a6",
                "e48bff2a06e32b9a71ebcd64da78302711d4274bc7f11071c2b0d63a621c8a90",
                "f050eaddf85d11a56f0b4d096c90a4e88cb5741256a18247970e73e012d8a2cb"
            ],
            [
                "ffbe81adfb3b8dcefc7840797696656f890a36089a6958f18385100a59c4b6ca",
                "e37d7fcd911e74e3817c0536b76d923a83be72fe1e1b54f8ee5bfedb8d0d4958",
                "0bfafc83f848ae0070a46db04313a0fe9783342ca6667dce7b9dcc4dcc4d5887"
            ]
        ]
    );
}

/// The newer source of the app is necessary for a map of a debug id too. A map does not name the last lines
/// of a file when they have no source, so a line after the last token is the same as a line with no token.
#[test]
fn with_a_debug_id_a_position_with_no_token_needs_a_newer_source_of_the_app() {
    let at_line = |line: u64, function: Option<&str>, stack: &[(&str, u64)]| {
        let mut event = vite_event("The cart is empty", stack);
        let oldest = event.frames_mut().next().unwrap();
        oldest.lineno = Some(line);
        oldest.function = function.map(str::to_owned);
        symbolicate::symbolicate(&mut event, &mut ByFile(vite_maps()));
        in_app(&event)
    };

    assert_eq!(at_line(9, None, &STACK_ONE), [false, true, true]);
    assert_eq!(
        at_line(9, None, &STACK_ONE[..1]),
        [true],
        "a person must see this frame"
    );
    assert_eq!(at_line(9, Some("parsed"), &STACK_ONE), [true; 3], "a name of the app");
}

/// A position that the map does not have can come from a wrong map. So a person sees the frame as before.
#[test]
fn a_position_outside_the_map_stays_code_of_the_app() {
    let wrong_line = |event: &mut Event| {
        for frame in event.frames_mut() {
            frame.lineno = Some(9);
        }
    };
    let mut before_the_first_position = vite_event("The cart is empty", &[(PAGE_ONE, 100)]);
    let mut on_another_line = vite_event("The cart is empty", &STACK_ONE);
    wrong_line(&mut on_another_line);
    let empty = symbolicate::parse(br#"{"version":3,"sources":[],"names":[],"mappings":""}"#).unwrap();
    let mut with_an_empty_map = vite_event("The cart is empty", &STACK_ONE);
    let empty = Arc::new(empty);
    let mut empty_maps = ByName(
        [PAGE_ONE, CART]
            .map(|file| (format!("~/build/{file}"), Arc::clone(&empty)))
            .into(),
    );

    symbolicate::symbolicate(&mut before_the_first_position, &mut vite_maps());
    symbolicate::symbolicate(&mut on_another_line, &mut vite_maps());
    symbolicate::symbolicate(&mut with_an_empty_map, &mut empty_maps);

    for event in [before_the_first_position, on_another_line, with_an_empty_map] {
        assert!(frames(&event).iter().all(|frame| frame.in_app));
    }
}

/// Vite and Rolldown give no map for the files that have only their own code. The name tells it. The
/// setting `[name].[hash].js` is usual too.
#[test]
fn a_file_of_the_bundler_with_no_map_is_known_by_its_name() {
    let in_app = |url: &str, maps: &mut ByName| {
        let mut event = vite_event("The cart is empty", &[(CART, 41)]);
        for frame in event.frames_mut() {
            frame.abs_path = Some(url.to_owned());
            frame.filename = Some(url.to_owned());
        }
        symbolicate::symbolicate(&mut event, maps);
        frames(&event)[0].in_app
    };
    let mut none = ByName(HashMap::new());

    for name in ["preload-helper", "modulepreload-polyfill", "rolldown-runtime"] {
        // A hash of Vite has uppercase and lowercase letters. A hex hash has lowercase letters only.
        for hash in ["-Cz78mqem", ".B2hYSXjf", ".BhzzBZKs", "-3f9c2a1b", ".3f9c2a1b"] {
            let url = format!("https://shop.example.com/build/{name}{hash}.js?v=1");
            assert!(!in_app(&url, &mut none), "{url}");
        }
    }
    for url in [
        "https://shop.example.com/build/image-preload-helper-Cz78mqem.js",
        "https://shop.example.com/build/b-rolldown-runtime-Cz78mqem.js",
        "https://shop.example.com/build/preload-helper.js",
        "https://shop.example.com/build/preload-helper.min.js",
        "https://shop.example.com/build/preload-helper.production.js",
        "https://shop.example.com/preload-helper/app-Cz78mqem.js",
        "/srv/app/dist/preload-helper-Cz78mqem.js",
    ] {
        assert!(in_app(url, &mut none), "{url}");
    }

    let cart = vite_maps().0.remove("~/build/cart-DFBrzpRk.js").unwrap();
    let mut with_a_map = ByName([("~/build/preload-helper-Cz78mqem.js".to_owned(), cart)].into());
    let url = "https://shop.example.com/build/preload-helper-Cz78mqem.js";
    assert!(in_app(url, &mut with_a_map), "the map has the source, so it wins");
}
