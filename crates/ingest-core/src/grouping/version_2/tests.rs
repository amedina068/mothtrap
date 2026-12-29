//! A visitor writes each string of an event. An event of version 3 gives its new hash to the issue with its
//! hash of version 2. So no such event can have the hash of an error of a script file.

use std::collections::HashSet;
use std::sync::Arc;

use serde_json::{Value, json};

use super::input;
use crate::grouping::{Version, group};
use crate::model::{Endpoint, Event};
use crate::normalize::Received;
use crate::normalize::mothtrap::{Batch, normalize};
use crate::symbolicate::{Maps, SourceMap, parse, symbolicate};
use crate::time;

const SCRIPT: &str = "https://shop.example.com/js/cart.js";
const PAGE: &str = "https://shop.example.com/cart/12";

/// The map of a build, for each file with a debug id.
struct ByDebugId(Arc<SourceMap>);

impl Maps for ByDebugId {
    fn map_for(&mut self, _url: &str, debug_id: Option<&str>) -> Option<Arc<SourceMap>> {
        debug_id.map(|_| Arc::clone(&self.0))
    }

    fn by_debug_id(&self) -> bool {
        true
    }
}

fn map() -> ByDebugId {
    let map = include_bytes!("../../../../../tests/fixtures/source-maps/dist/app-3f9c2a1b.js.map");
    ByDebugId(Arc::new(parse(map).expect("a source map")))
}

fn frame(url: &str, function: &str, column: u32, in_app: Option<bool>) -> Value {
    json!({ "abs_path": url, "file": url, "function": function, "line": 1, "column": column, "in_app": in_app })
}

/// The event of the worker before the grouping. The files of `debug_ids` have a source map.
fn event(
    page: &str,
    exceptions: &[Vec<Value>],
    stacktrace: &[Value],
    debug_ids: &[&str],
    maps: &mut ByDebugId,
) -> Event {
    let exceptions: Vec<Value> = exceptions
        .iter()
        .map(|frames| json!({ "type": "TypeError", "message": "cart is undefined", "frames": frames }))
        .collect();
    let images: Vec<Value> = debug_ids
        .iter()
        .map(|url| json!({ "type": "sourcemap", "code_file": url, "debug_id": "0198c6b2-3f7a-7e2b-9b57-0c8e4a1d2f35" }))
        .collect();
    let data = json!({
        "platform": "javascript",
        "request": { "url": page },
        "exceptions": exceptions,
        "stacktrace": { "frames": stacktrace },
        "debug_meta": { "images": images },
    });
    let received = Received {
        event_id: "0198c6b2-3f7a-7e2b-9b57-0c8e4a1d2f35".into(),
        received_at: time::parse_text("2026-12-24T12:00:00Z").expect("a time"),
        client_ip: None,
        user_agent: None,
        endpoint: Endpoint::Batch,
    };
    let batch = Batch {
        sdk: None,
        sent_at: None,
    };
    let mut event = normalize(&data, &batch, &received).expect("a valid event");
    symbolicate(&mut event, maps);
    event
}

/// The frames of real errors of script files, newest first.
fn errors_of_files() -> Vec<Vec<Value>> {
    let long = format!("https://shop.example.com/{}cart.js", "a/".repeat(140));
    let build = "https://shop.example.com/build/assets/app-3f9c2a1b.js";
    let livewire = frame(
        "https://shop.example.com/vendor/livewire/livewire.js",
        "load",
        9,
        Some(false),
    );
    let positions = [("e", 48), ("", 134), ("t", 127), ("n", 161), ("", 213), ("", 236)];
    vec![
        vec![frame(SCRIPT, "openCart", 8, None)],
        vec![livewire.clone()],
        vec![frame(SCRIPT, "openCart", 8, None), livewire],
        vec![frame(&long, "openCart", 8, None)],
        vec![frame("https://shop.example.com/a:b/cart.js", "openCart", 8, None)],
        vec![frame("https://shop.example.com/js/LIB.JS", "openCart", 8, None)],
        // With its map, this error has the sources of the build.
        positions
            .map(|(name, column)| frame(build, name, column, None))
            .to_vec(),
    ]
}

/// The URLs that a visitor sends. The page of the event has the origin of the URL.
fn urls() -> Vec<String> {
    let mut urls: Vec<String> = [
        PAGE,
        "https://shop.example.com",
        "https://shop.example.com/",
        "https://shop.example.com/a",
        "https://shop.example.com/js/cart",
        "https://shop.example.com/js/CART.JS",
        "https://shop.example.com/LIB.JS",
        "https://shop.example.com/a/Loader.Js:openCart",
        "https://shop.example.com/js/cart.js/",
        "https://shop.example.com/js/cart.js:openCart",
        "https://shop.example.com/?/js/cart.js",
        "https://shop.example.com/vendor/livewire/livewire.js#top",
        "https://app.js",
        "https://app.js/",
        "https://app.js?v=3",
        "https://app.js:8443",
        "https://app.js:8443/",
        "https://example.ts",
        "https://preload-helper-Cz78mqem.js",
        "https://preload-helper-Cz78mqem.js/",
        "https://preload-helper-Cz78mqem.js/cart/12",
        "https://shop.example.com/preload-helper-Cz78mqem.js",
        "https://shop.example.com/webpack/bootstrap",
    ]
    .map(str::to_owned)
    .to_vec();
    urls.push(format!("https://shop.example.com/{}orders", "a/".repeat(140)));
    urls
}

fn origin(url: &str) -> &str {
    let host = url.split_once("://").map_or("", |(_, rest)| rest);
    let host = host.split(['/', '?', '#']).next().unwrap_or_default();
    url.split_at("https://".len() + host.len()).0
}

/// True for the part of a frame with no `cart.js:`, `LIB.JS:` or `...:`, which end the place of a script file.
fn has_no_script(part: &str) -> bool {
    let of_a_frame = part.starts_with("frame:") || part.starts_with("code:");
    let ends = [
        "js", "mjs", "cjs", "jsx", "ts", "mts", "cts", "tsx", "vue", "svelte", "astro", "wasm", "..",
    ];
    let part = part.to_lowercase();
    of_a_frame && !ends.iter().any(|end| part.contains(&format!(".{end}:")))
}

/// The events that a visitor makes from the frames of a real error and one URL: the exceptions and the
/// frames of the top-level stack trace.
fn copies(real: &[Value], url: &str) -> Vec<(Vec<Vec<Value>>, Vec<Value>)> {
    let mut copies = Vec::new();
    let mut replaced = real.to_vec();
    for frame in &mut replaced {
        frame["abs_path"] = json!(url);
        frame["file"] = json!(url);
    }
    copies.push((vec![replaced], vec![]));
    for in_app in [None, Some(true), Some(false)] {
        for function in ["openCart", "", "b/cart.js:openCart"] {
            let added = frame(url, function, 1, in_app);
            let newest = [std::slice::from_ref(&added), real].concat();
            let oldest = [real, std::slice::from_ref(&added)].concat();
            let twice = [real, &[added.clone(), added.clone()][..]].concat();
            copies.extend([
                (vec![newest], vec![]),
                (vec![oldest], vec![]),
                (vec![twice], vec![]),
                (vec![vec![added.clone()]], vec![]),
                (vec![real.to_vec(), vec![added.clone()]], vec![]),
                (vec![vec![added.clone()], real.to_vec()], vec![]),
                (vec![real.to_vec()], vec![added]),
            ]);
        }
    }
    copies
}

#[test]
fn no_event_of_version_3_has_the_hash_of_a_script_file() {
    let mut maps = map();
    let build = "https://shop.example.com/build/assets/app-3f9c2a1b.js";
    let errors = errors_of_files();
    let mut of_files = HashSet::new();
    for frames in &errors {
        for debug_ids in [&[][..], &[build][..]] {
            let grouping = group(&event(PAGE, std::slice::from_ref(frames), &[], debug_ids, &mut maps));
            assert_eq!(grouping.version_2, None, "{frames:?}");
            of_files.insert(grouping.fingerprint);
        }
    }
    // The library frame does not change the hash of `cart.js`, and the map changes the hash of the build.
    assert_eq!(of_files.len(), errors.len());

    let (mut inline, mut same) = (0, 0);
    let mut wrong = Vec::new();
    for url in urls() {
        let page = format!("{}/", origin(&url));
        for (exceptions, stacktrace) in errors.iter().flat_map(|real| copies(real, &url)) {
            for debug_ids in [&[][..], &[build, url.as_str()][..]] {
                let event = event(&page, &exceptions, &stacktrace, debug_ids, &mut maps);
                let grouping = group(&event);
                let Some((version_2, _)) = grouping.version_2 else {
                    same += usize::from(of_files.contains(&grouping.fingerprint));
                    continue;
                };
                inline += 1;
                // The text of the hash has a part with no script file in it.
                let input = input(&event, Version::Two);
                let mut parts = input.primary.iter().flatten();
                assert!(parts.any(|part| has_no_script(part)), "{url}: {:?}", input.primary);
                if of_files.contains(&version_2) {
                    wrong.push(format!("{url}, map: {}, {exceptions:?}", debug_ids.len()));
                }
            }
        }
    }
    let first: Vec<_> = wrong.iter().take(12).collect();
    assert!(wrong.is_empty(), "{} events, for example {first:#?}", wrong.len());
    // The table has both types of event.
    assert!(
        inline > 1000 && same > 1000,
        "{inline} inline, {same} with the hash of a file"
    );
}
