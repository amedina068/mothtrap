//! Version 3 of the grouping: an error of an inline `<script>`. The URL of its frame is the URL of the
//! page, so the path, the query and the line change for each page. The events are synthetic. They have
//! the shape that Firefox and Chrome give.

#![expect(clippy::expect_used, reason = "the test helpers stop the test on the first failure")]

mod support;

use std::collections::HashSet;
use std::sync::LazyLock;

use ingest_core::finish::finish;
use ingest_core::grouping::{Grouping, Version};
use ingest_core::limits::MAX_SYMBOL_CHARS;
use ingest_core::normalize::mothtrap::is_inline_script;
use ingest_core::scrub::Scrubber;
use ingest_core::signature::sign;
use ingest_core::symbolicate::frame_url;
use serde_json::{Value, json};
use support::{batch, event, received};

static SCRUBBER: LazyLock<Scrubber> = LazyLock::new(|| Scrubber::new(true, None));

const SHOP: &str = "https://shop.example.com";
const FIREFOX: &str = "can't access property \"open\", cart is undefined";

fn grouping(data: &Value) -> Grouping {
    let event = event(data, &json!({ "name": "test" }), None).expect("the event has a valid form");
    finish(event, &SCRUBBER).expect("the event has a row").1
}

/// An error on the page at `path`, with the frames as `(URL, function, line)`, newest first.
fn error(path: &str, message: &str, frames: &[(&str, Value, u32)]) -> Value {
    let frames: Vec<Value> = frames
        .iter()
        .map(|(url, function, line)| {
            let url = if url.starts_with('/') {
                format!("{SHOP}{url}")
            } else {
                (*url).to_owned()
            };
            json!({ "abs_path": url, "file": url, "function": function, "line": line, "column": 31 })
        })
        .collect();
    json!({
        "platform": "javascript",
        "level": "error",
        "request": { "url": format!("{SHOP}{path}") },
        "exceptions": [{ "type": "TypeError", "message": message, "frames": frames }],
    })
}

/// The error of a callback with no name in an inline script. The page has the URL of the frame.
fn on_page(path: &str, line: u32) -> Value {
    error(path, FIREFOX, &[(path, json!(""), line)])
}

/// The fingerprint and the hash of all the frames.
fn hashes(data: &Value) -> (String, Option<String>) {
    let grouping = grouping(data);
    (grouping.fingerprint, grouping.secondary_hash)
}

#[track_caller]
fn assert_two_issues(a: &Value, b: &Value) {
    let ((a, a_all), (b, b_all)) = (hashes(a), hashes(b));
    assert_ne!(a, b);
    assert!(
        a_all.is_none() || a_all != b_all,
        "the hash of all the frames joins the errors"
    );
}

#[test]
fn one_error_on_many_pages_is_one_issue() {
    let first = hashes(&on_page("/cart/12", 262));
    for (path, line) in [
        ("/cart/12", 318),
        ("/orders/981?step=2", 262),
        ("/orders/981#top", 262),
        ("/", 207),
        ("/figures/hulk.v2", 262),
        ("/legacy/index.php", 262),
        ("/help/", 262),
    ] {
        assert_eq!(hashes(&on_page(path, line)), first, "{path}:{line}");
    }
}

/// A router changes the URL of the page with no load. The frame keeps the URL of the first page.
#[test]
fn a_navigation_with_no_load_does_not_change_the_issue() {
    let loaded = on_page("/cart/12", 262);
    let later = error("/orders/981", FIREFOX, &[("/cart/12", json!(""), 262)]);
    assert_eq!(hashes(&loaded), hashes(&later));
}

#[test]
fn two_errors_of_inline_scripts_are_two_issues() {
    let cart = on_page("/cart/12", 262);
    let menu = error(
        "/cart/12",
        "can't access property \"open\", menu is undefined",
        &[("/cart/12", json!(""), 262)],
    );
    assert_two_issues(&cart, &menu);

    // Each page can have its own function with this name, so the name is not enough.
    let named = |path, message, name| error(path, message, &[(path, json!(name), 262)]);
    for name in ["init", "HTMLButtonElement.onclick"] {
        let cart = named("/cart/12", "cart is undefined", name);
        assert_two_issues(&cart, &named("/orders/981", "order is undefined", name));
        assert_eq!(hashes(&cart), hashes(&named("/orders/981", "cart is undefined", name)));
    }
    assert_two_issues(
        &named("/cart", "x is undefined", "init"),
        &named("/cart", "x is undefined", "load"),
    );
}

/// Many scripts give this message, and each one is at its own column. The line changes with the page.
#[test]
fn one_message_in_two_inline_scripts_is_two_issues() {
    let at = |path: &str, line: u32, column: Value| {
        let mut event = error(
            path,
            "Cannot read properties of null (reading 'addEventListener')",
            &[(path, json!(null), line)],
        );
        event["exceptions"][0]["frames"][0]["column"] = column;
        event
    };
    let menu = at("/cart/12", 262, json!(31));
    assert_eq!(hashes(&menu), hashes(&at("/orders/981", 318, json!(31))));
    assert_two_issues(&menu, &at("/cart/12", 262, json!(44)));

    // With no column, only the message decides.
    let no_column = at("/cart/12", 262, json!(null));
    assert_eq!(hashes(&no_column), hashes(&at("/orders/981", 318, json!(null))));
    assert_two_issues(&menu, &no_column);
}

/// Version 2 does not read the inline frame in the hash that finds the issue. So the event has the hash of
/// an error of the file, and version 3 must not give this issue another hash.
#[test]
fn an_inline_frame_that_does_not_count_keeps_version_2() {
    let with = |file: bool, inline: bool| {
        let frames = [("/js/cart.js", json!("openCart"), 3), ("/cart/12", json!(null), 41)];
        let mut event = error("/cart/12", FIREFOX, &frames);
        event["exceptions"][0]["frames"][0]["in_app"] = json!(file);
        event["exceptions"][0]["frames"][1]["in_app"] = json!(inline);
        grouping(&event).version()
    };
    assert_eq!(with(true, false), Version::Two);
    assert_eq!(with(true, true), Version::Three);
    assert_eq!(with(false, true), Version::Three);
    // With no frame of the app, each frame counts.
    assert_eq!(with(false, false), Version::Three);
}

/// The issue page runs the rule on the stored frame, which has the module of the ingest. No source map can
/// change the frame of an inline script.
#[track_caller]
fn assert_the_issue_page_agrees(data: &Value, what: &str) {
    let mut event = event(data, &json!({ "name": "test" }), None).expect("the event has a valid form");
    let page = event.request.as_ref().and_then(|request| request.url.clone());
    for frame in event.frames_mut() {
        let (abs_path, file) = (frame.abs_path.as_deref(), frame.filename.as_deref());
        let inline = is_inline_script(page.as_deref(), abs_path, file, frame.module.as_deref());
        assert_eq!(inline, frame.notes.inline_script, "{what}");
        assert!(!inline || frame_url(frame).is_none(), "{what}");
    }
}

/// A visitor can send each string of a frame. When the event gets version 3, the issue with its hash of
/// version 2 takes a new hash. So this hash must not be the hash of an error of a file.
#[test]
fn no_frame_of_a_file_becomes_an_inline_script() {
    let long = format!("{SHOP}/{}", "a/".repeat(140));
    let long_file = format!("{long}cart.js");
    // The ingest cuts a long module, so these two pages have the module of `long_file`.
    let long_page = format!("{long}orders");
    let kept: String = long_file.chars().take(SHOP.len() + 1 + MAX_SYMBOL_CHARS - 3).collect();
    let cut = format!("{kept}...");
    let file = format!("{SHOP}/js/cart.js");
    let one_frame = |abs_path: Option<&str>, file: Option<&str>, module: Option<&str>| {
        let mut event = error("/", FIREFOX, &[("/", json!("openCart"), 3)]);
        let frame = &mut event["exceptions"][0]["frames"][0];
        frame["abs_path"] = json!(abs_path);
        frame["file"] = json!(file);
        frame["module"] = json!(module);
        event
    };
    let files: HashSet<String> = [
        one_frame(Some(&file), Some(&file), None),
        one_frame(Some(&long_file), Some(&long_file), None),
        one_frame(None, Some("js/cart.js"), None),
        one_frame(None, Some("/js/cart.js"), None),
        one_frame(Some(&file), Some("src/cart.ts"), Some("src/cart.ts")),
        one_frame(None, None, Some("js/cart.js")),
    ]
    .iter()
    .map(|event| grouping(event).fingerprint)
    .collect();
    assert!(files.len() > 3, "{files:?}");

    let (root, page) = (format!("{SHOP}/"), format!("{SHOP}/cart/12"));
    let (folder, query, upper) = (
        format!("{file}/"),
        format!("{SHOP}/?/js/cart.js"),
        format!("{SHOP}/js/cart.JS"),
    );
    let paths = [
        "",
        SHOP,
        &root,
        &page,
        &file,
        &folder,
        &query,
        &upper,
        &long,
        &long_file,
        &long_page,
        &cut,
        "js/cart.js",
        "/js/cart.js",
        "src/cart.ts",
    ];
    let paths: Vec<Option<&str>> = paths.into_iter().map(Some).chain([None]).collect();
    let modules = [None, Some(""), Some("js/cart.js"), Some("src/cart.ts"), Some("cart/12")];
    let (mut inline, mut same) = (0, 0);
    for (abs_path, file, module) in paths
        .iter()
        .flat_map(|abs_path| paths.iter().map(move |file| (*abs_path, *file)))
        .flat_map(|(abs_path, file)| modules.map(|module| (abs_path, file, module)))
    {
        let data = one_frame(abs_path, file, module);
        let what = format!("{abs_path:?} {file:?} {module:?}");
        assert_the_issue_page_agrees(&data, &what);
        let grouping = grouping(&data);
        if let Some((version_2, _)) = &grouping.version_2 {
            inline += 1;
            assert!(!files.contains(version_2), "{what}");
        } else {
            same += usize::from(files.contains(&grouping.fingerprint));
        }
    }
    // The table has both types of event.
    assert!(
        inline > 5 && same > 20,
        "{inline} inline, {same} with the hash of a file"
    );
}

/// The inline script only starts the function of the file, so the file and the function decide.
#[test]
fn an_inline_script_that_calls_a_file_does_not_split_the_issue() {
    let call = |path, message, line| {
        let file = ("/build/assets/app-BSAFX8RB.js", json!("openCart"), 1);
        error(path, message, &[file, (path, json!(null), line)])
    };
    let first = hashes(&call("/cart/12", FIREFOX, 41));
    assert_eq!(
        hashes(&call(
            "/orders/981",
            "Cannot read properties of undefined (reading 'open')",
            77
        )),
        first
    );
}

#[test]
fn a_script_file_is_not_an_inline_script() {
    let page = Some("https://shop.example.com/cart/12?step=2");
    let inline = |url| is_inline_script(page, Some(url), Some(url), None);
    for url in [
        "https://shop.example.com/cart/12?step=2",
        "https://shop.example.com/orders/981",
        "https://shop.example.com/",
        "https://shop.example.com",
        "https://shop.example.com/users/ana.lopez",
        "https://shop.example.com/index.html",
        "https://shop.example.com/cart/12 line 262 > eval",
    ] {
        assert!(inline(url), "{url}");
    }
    for url in [
        "https://www.googletagmanager.com/gtag/js?id=G-1",
        "https://shop.example.com.evil.example/cart/12",
        "http://shop.example.com/cart/12",
        "https://shop.example.com:8443/cart/12",
        "https://shop.example.com/js/cart.js?v=3",
        "https://shop.example.com/js/cart.mjs",
        "https://shop.example.com/js/LIB.JS",
        "https://shop.example.com/js/cart.js line 3 > eval",
        "https://shop.example.com/src/App.tsx?t=1766900000000",
        "https://shop.example.com/src/Cart.vue?vue&type=script&lang.ts",
        "https://shop.example.com/@vite/client",
        "https://shop.example.com/@react-refresh",
        "https://shop.example.com/@id/__x00__plugin",
        "blob:https://shop.example.com/0198c6b2",
        "/cart/12",
        "<anonymous>",
        "",
    ] {
        assert!(!inline(url), "{url}");
    }

    let url = "https://shop.example.com/cart/12";
    // With no origin of the page, nothing tells that the frame is a page.
    for page in [None, Some(""), Some("/cart/12"), Some("file:///C:/shop/index.html")] {
        assert!(!is_inline_script(page, Some(url), None, None), "{page:?}");
    }
    let local = Some("file:///C:/a.html");
    assert!(!is_inline_script(local, local, local, None));
    // The module of the ingest is the path. Another module comes from the SDK.
    assert!(is_inline_script(page, Some(url), Some(url), Some("cart/12")));
    assert!(!is_inline_script(page, Some(url), Some(url), Some("cart/page")));
    // One string is sufficient, and two strings must be the same.
    assert!(is_inline_script(page, None, Some(url), None));
    assert!(is_inline_script(page, Some(url), None, None));
    assert!(!is_inline_script(
        page,
        Some(url),
        Some("https://shop.example.com/"),
        None
    ));
    assert!(!is_inline_script(page, None, None, Some("cart/12")));
}

/// Only an event with an inline frame has the hashes of version 2 too, so only such an event looks for
/// an issue with them.
#[test]
fn only_an_event_of_an_inline_script_has_version_3() {
    let inline = grouping(&on_page("/cart/12", 262));
    assert_eq!(inline.version(), Version::Three);
    let version_2 = inline.version_2.expect("the hashes of version 2");
    assert_ne!(version_2.0, inline.fingerprint);

    let file = error("/cart/12", FIREFOX, &[("/js/cart.js", json!("openCart"), 3)]);
    assert_eq!(
        (grouping(&file).version(), grouping(&file).version_2),
        (Version::Two, None)
    );

    // The fingerprint of the app has the same hash in each version.
    let mut custom = on_page("/cart/12", 262);
    custom["fingerprint"] = json!(["cart"]);
    assert_eq!(
        (grouping(&custom).version(), grouping(&custom).version_2),
        (Version::Two, None)
    );
}

/// The old issue or the discarded group of each page can be another one. So the repeats of a loop on
/// two pages do not count as one signature.
#[test]
fn the_signature_has_the_hashes_of_version_2() {
    let signature = |data: &Value| {
        let sdk = json!({ "name": "test" });
        sign(data.to_string().as_bytes(), &batch(&sdk), &received(), &SCRUBBER).expect("a signature")
    };
    let cart = signature(&on_page("/cart/12", 262));
    assert_eq!(cart, signature(&on_page("/cart/12", 318)));
    assert_ne!(cart, signature(&on_page("/orders/981", 262)));
}

#[test]
fn the_culprit_says_that_the_script_is_inline() {
    let culprit = |function: Value| grouping(&error("/cart/12", FIREFOX, &[("/cart/12", function, 262)])).culprit;
    for no_name in [json!(null), json!(""), json!("?"), json!("<anonymous>")] {
        assert_eq!(culprit(no_name).as_deref(), Some("Inline script"));
    }
    assert_eq!(culprit(json!("openCart")).as_deref(), Some("openCart"));
    // The name of the function around the callback tells more.
    assert_eq!(culprit(json!("openCart/<")).as_deref(), Some("openCart/<"));
}
