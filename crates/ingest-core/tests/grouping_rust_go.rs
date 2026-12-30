//! The rules of the grouping and of the in-app frames for the events of Rust and Go. The frames have the
//! form that the two SDKs send, newest first.

#![expect(clippy::expect_used, reason = "the test helpers stop the test on the first failure")]

mod support;

use ingest_core::finish::finish;
use ingest_core::grouping::{Grouping, Version};
use ingest_core::scrub::Scrubber;
use serde_json::{Value, json};
use support::event;

const LANGUAGES: [&str; 2] = ["rust", "go"];

fn grouping(data: &Value) -> Grouping {
    let event = event(data, &json!({ "name": "test" }), None).expect("the event has a valid form");
    let (_, grouping) = finish(event, &Scrubber::new(true, None)).expect("the event has a row");
    grouping
}

/// The worker finds an issue with the fingerprint or with the second hash.
fn same_issue(a: &Value, b: &Value) -> bool {
    let (a, b) = (grouping(a), grouping(b));
    a.fingerprint == b.fingerprint || (a.secondary_hash.is_some() && a.secondary_hash == b.secondary_hash)
}

fn exception(ty: &str, message: &str, mechanism: &str, frames: &Value) -> Value {
    json!({ "type": ty, "message": message, "mechanism": { "type": mechanism }, "frames": frames })
}

fn of(platform: &str, exceptions: &[Value]) -> Value {
    json!({ "platform": platform, "level": "error", "exceptions": exceptions })
}

/// The frames of the one function that captures each error of the app.
fn handler(platform: &str) -> Value {
    match platform {
        "rust" => json!([
            { "function": "into_response", "module": "shop::errors", "file": "src/errors.rs", "line": 21 },
            {
                "function": "call",
                "module": "axum::routing::route",
                "file": "/usr/local/cargo/registry/src/index.crates.io-1949cf8c6b5b557f/axum-0.8.1/src/routing/route.rs",
                "line": 104,
            },
        ]),
        _ => json!([
            { "function": "WriteError", "module": "example.com/shop/web", "file": "web/errors.go", "line": 21 },
            { "function": "HandlerFunc.ServeHTTP", "module": "net/http", "file": "$GOROOT/src/net/http/server.go", "line": 2322 },
        ]),
    }
}

#[test]
fn the_errors_of_one_central_handler_are_one_issue_for_each_message() {
    for platform in LANGUAGES {
        for mechanism in ["generic", "slog", "tracing", "log"] {
            let error = |message| of(platform, &[exception("Error", message, mechanism, &handler(platform))]);
            let first = error("the order 145 has no address");
            assert!(same_issue(&first, &error("the order 982 has no address")), "{platform}");
            assert!(!same_issue(&first, &error("the card is not valid")), "{platform}");
        }
        // An event from curl can have no mechanism.
        let bare = |message: &str| {
            let error = json!({ "type": "Error", "message": message, "frames": handler(platform) });
            of(platform, &[error])
        };
        assert!(!same_issue(&bare("no address"), &bare("no card")), "{platform}");
    }
}

/// Only the first exception has frames, so the message of a cause is its only fact.
#[test]
fn the_message_of_a_linked_error_counts() {
    for platform in LANGUAGES {
        let error = |cause| {
            let first = exception("Error", "the payment failed", "generic", &handler(platform));
            of(platform, &[first, exception("Cause", cause, "chained", &json!([]))])
        };
        let first = error("connection refused");
        assert!(same_issue(&first, &error("connection refused")), "{platform}");
        assert!(!same_issue(&first, &error("the card expired")), "{platform}");
    }
}

#[test]
fn the_message_of_a_panic_does_not_count() {
    for platform in LANGUAGES {
        let panic = |message, frames: &Value| of(platform, &[exception("panic", message, "panic", frames)]);
        let first = panic("the key 'ana' is not in the map", &handler(platform));
        assert!(
            same_issue(&first, &panic("the key 'luis' is not in the map", &handler(platform))),
            "{platform}"
        );

        let mut other = handler(platform);
        other[0]["function"] = json!("other");
        assert!(
            !same_issue(&first, &panic("the key 'ana' is not in the map", &other)),
            "{platform}"
        );
    }
}

/// With no frame of the app, the library frames do not tell the fault. So the message of a panic counts.
#[test]
fn a_panic_with_no_frame_of_the_app_has_its_message() {
    for platform in LANGUAGES {
        let frames = json!([handler(platform)[1]]);
        let panic = |message| of(platform, &[exception("panic", message, "panic", &frames)]);
        assert!(!same_issue(&panic("no address"), &panic("no card")), "{platform}");
    }
}

/// `errors.Join` writes the messages of its members in the order in which the tasks ended.
#[test]
fn the_order_of_a_go_group_does_not_count() {
    let group = |members: &[&str], frames: &Value| {
        let mut first = exception("*errors.joinError", &members.join("\n"), "generic", frames);
        first["mechanism"]["exception_id"] = json!(0);
        first["mechanism"]["is_exception_group"] = json!(true);
        let members = members.iter().enumerate().map(|(index, message)| {
            let mut member = exception("*errors.errorString", message, "chained", &json!([]));
            member["mechanism"]["exception_id"] = json!(index + 1);
            member["mechanism"]["parent_id"] = json!(0);
            member["mechanism"]["source"] = json!(format!("errors[{index}]"));
            member
        });
        of("go", &std::iter::once(first).chain(members).collect::<Vec<_>>())
    };
    let library = json!([handler("go")[1]]);
    for frames in [handler("go"), library] {
        let first = group(&["no address", "no card"], &frames);
        assert!(same_issue(&first, &group(&["no card", "no address"], &frames)));
        assert!(!same_issue(&first, &group(&["no card", "no stock"], &frames)));
    }
    // A group with no member has only its own message.
    let frames = handler("go");
    assert!(!same_issue(&group(&[], &frames), &group(&["no card"], &frames)));
}

/// One panic in a function, with the source lines when the server has them.
fn panic_in(platform: &str, function: &str, message: &str, lines: Option<(&str, &str)>) -> Value {
    let mut frame = json!({ "function": function, "module": "shop", "file": "routes", "line": 9 });
    if let Some((start, line)) = lines {
        frame["context"] = json!({ "pre": [start], "line": line, "post": [] });
    }
    of(platform, &[exception("panic", message, "panic", &json!([frame]))])
}

#[test]
fn the_number_of_a_go_closure_does_not_count() {
    let lines = Some((
        "\tmux.HandleFunc(\"/pay\", func(w http.ResponseWriter, r *http.Request) {",
        "\t\tpay(nil)",
    ));
    for (before, after) in [
        ("(*Server).handle.func2", "(*Server).handle.func3"),
        ("(*Server).handle.func2.1", "(*Server).handle.func4.2"),
        ("(*Server).handle.func2.1", "(*Server).handle.func2.func1"),
        ("main.gowrap1", "main.gowrap2"),
        ("main.func1.deferwrap1", "main.func2.deferwrap3"),
        ("main-range1", "main-range2"),
        ("(*Server).handle-fm", "(*Server).handle"),
        ("init.0", "init.1"),
    ] {
        for lines in [lines, None] {
            let first = panic_in("go", before, "nil map", lines);
            assert!(
                same_issue(&first, &panic_in("go", after, "nil map", lines)),
                "{before} {after}"
            );
        }
    }
}

/// The routes of a Go server are often closures of one function. With no number, their names are equal.
#[test]
fn two_go_closures_of_one_function_are_two_issues() {
    let route = |path: &str| format!("\tmux.HandleFunc(\"{path}\", func(w http.ResponseWriter, r *http.Request) {{");
    let (pay, cart) = (route("/pay"), route("/cart"));
    let line = "\t\trender(w, load(r))";
    let panic = |function, start: &str| panic_in("go", function, "nil pointer", Some((start, line)));
    assert!(!same_issue(&panic("routes.func1", &pay), &panic("routes.func2", &cart)));
    assert!(same_issue(&panic("routes.func1", &pay), &panic("routes.func2", &pay)));

    // A server with no source files sends no lines. Then the message counts.
    let bare = |function, message| panic_in("go", function, message, None);
    assert!(!same_issue(
        &bare("routes.func1", "nil pointer"),
        &bare("routes.func2", "index out of range")
    ));
    assert!(same_issue(
        &bare("routes.func1", "nil pointer"),
        &bare("routes.func2", "nil pointer")
    ));
    // A function with a name needs no line and no message.
    assert!(same_issue(
        &bare("routes", "nil pointer"),
        &bare("routes", "index out of range")
    ));
}

/// The compiler writes `{{closure}}` or `{closure#0}`. The code of an `async fn` is in a closure.
#[test]
fn a_rust_function_with_a_closure_in_its_name_has_a_name() {
    for (a, b) in [
        ("pay", "pay::{{closure}}"),
        ("pay", "pay::{closure#0}"),
        ("pay::{{closure}}::inner", "pay::{closure#0}::inner"),
        ("pay::{closure#1}::inner", "pay::{closure#2}::inner"),
    ] {
        // A name needs no message, so the two messages are one issue.
        let first = panic_in("rust", a, "no address", None);
        assert!(same_issue(&first, &panic_in("rust", b, "no card", None)), "{a} {b}");
        let other = panic_in("rust", "refund::{{closure}}", "no address", None);
        assert!(!same_issue(&first, &other), "{a}");
    }
    let bare = |message| panic_in("rust", "{{closure}}", message, None);
    assert!(!same_issue(&bare("no address"), &bare("no card")));

    let in_module = |module: &str| {
        let frame = json!({ "function": "inner", "module": module, "file": "src/main.rs" });
        of("rust", &[exception("panic", "no address", "panic", &json!([frame]))])
    };
    assert!(same_issue(
        &in_module("shop::pay::{closure#0}"),
        &in_module("shop::pay::{closure#1}")
    ));
    assert!(!same_issue(&in_module("shop::pay"), &in_module("shop::refund")));
}

/// The same events with another platform keep the rules that they had.
#[test]
fn two_async_functions_with_no_name_are_two_issues() {
    // A build with `debug = "line-tables-only"` gives this name to each `async fn` of a file.
    let name = "{async_fn#0}";
    let stock = |lines| {
        panic_in(
            "rust",
            name,
            "index out of bounds: the len is 0 but the index is 145",
            lines,
        )
    };
    let total = |lines| panic_in("rust", name, "the order 145 has no total", lines);
    assert!(!same_issue(&stock(None), &total(None)));
    let other = panic_in("rust", name, "the order 982 has no total", None);
    assert!(same_issue(&total(None), &other));

    let line = Some(("async fn stock(id: u32) {", "    left[id]"));
    let other_line = Some(("async fn total(id: u32) {", "    found.unwrap()"));
    assert!(!same_issue(&stock(line), &stock(other_line)));
}

#[test]
fn the_rules_apply_only_to_rust_and_go() {
    for platform in ["php", "node", "python", "other"] {
        let error = |message| of(platform, &[exception("Error", message, "generic", &handler("go"))]);
        assert!(same_issue(&error("no address"), &error("no card")), "{platform}");
        let named = |function| panic_in(platform, function, "nil map", None);
        assert!(
            !same_issue(&named("handle.func1"), &named("handle.func2")),
            "{platform}"
        );
    }
}

/// The two platforms have version 2. A new version is only for a rule that changes the hash of an issue
/// that an SDK made.
#[test]
fn the_events_of_rust_and_go_have_the_current_version() {
    for platform in LANGUAGES {
        let error = of(
            platform,
            &[exception("Error", "no card", "generic", &handler(platform))],
        );
        assert_eq!(grouping(&error).version(), Version::CURRENT);
    }
}

/// The in-app value of each frame, newest first, and the culprit.
fn app_frames(platform: &str, frames: &Value) -> (Vec<bool>, Option<String>) {
    let data = of(platform, &[exception("Error", "no card", "generic", frames)]);
    let event = event(&data, &json!({ "name": "test" }), None).expect("a valid event");
    let (event, grouping) = finish(event, &Scrubber::new(true, None)).expect("the event has a row");
    let values = event.exception.expect("an exception").values;
    let frames = values.into_iter().next().and_then(|value| value.stacktrace);
    let in_app = frames
        .expect("the frames")
        .frames
        .iter()
        .rev()
        .map(|frame| frame.in_app)
        .collect();
    (in_app, grouping.culprit)
}

#[test]
fn a_library_frame_of_rust_is_not_in_the_app() {
    let std = "/rustc/20ddd01716a87c0fcf06ae4752d85a4abc15bcdf/library/core/src/result.rs";
    let axum = "/usr/local/cargo/registry/src/index.crates.io-1949cf8c6b5b557f/axum-0.8.1/src/serve.rs";
    let frames = json!([
        { "function": "expect", "module": "core::result", "file": std },
        { "function": "pay", "module": "shop::orders", "file": "src/orders.rs", "abs_path": "/srv/shop/src/orders.rs" },
        { "function": "run", "module": "axum::serve", "file": axum },
        // The rule of the app wins.
        { "function": "run", "module": "axum::serve", "file": axum, "in_app": true },
        { "function": "total", "module": "shop::orders", "file": "src/orders.rs", "in_app": false },
    ]);
    assert_eq!(
        app_frames("rust", &frames),
        (vec![false, true, false, true, false], Some("pay".to_owned()))
    );
}

/// A release build with no debug information gives no file and no line.
#[test]
fn a_rust_frame_with_no_file_has_the_rule_of_its_module() {
    let frames = json!([
        { "function": "unwrap_failed", "module": "core::result" },
        { "function": "pay", "module": "shop::orders" },
        { "function": "poll", "module": "tokio::runtime::task::core" },
        { "function": "call_once", "module": "<F as core::ops::function::FnOnce<A>>" },
        { "function": "lang_start_internal", "module": "std::rt" },
        { "function": "run", "module": "tokio::runtime", "in_app": true },
        { "function": "main" },
    ]);
    let expected = vec![false, true, false, false, false, true, false];
    assert_eq!(app_frames("rust", &frames), (expected, Some("pay".to_owned())));

    // A frame with a file does not need the rule: the app can have a crate with such a name.
    let with_file = json!([{ "function": "pay", "module": "tower::orders", "file": "src/orders.rs" }]);
    assert_eq!(app_frames("rust", &with_file).0, [true]);
}

#[test]
fn a_library_frame_of_go_is_not_in_the_app() {
    let frames = json!([
        { "function": "(*DB).QueryContext", "module": "database/sql", "file": "$GOROOT/src/database/sql/sql.go" },
        {
            "function": "(*Orders).Pay",
            "module": "example.com/shop/orders",
            "file": "orders/pay.go",
            "abs_path": "/srv/shop@v1.2.3/orders/pay.go",
        },
        { "function": "(*Context).Next", "module": "github.com/gin-gonic/gin", "file": "github.com/gin-gonic/gin@v1.10.0/context.go" },
        { "function": "(*Orders).Pay-fm", "module": "example.com/shop/orders", "file": "<autogenerated>" },
        { "function": "goexit", "module": "runtime", "file": "$GOROOT/src/runtime/asm_amd64.s" },
    ]);
    assert_eq!(
        app_frames("go", &frames),
        (vec![false, true, false, false, false], Some("(*Orders).Pay".to_owned()))
    );
}
