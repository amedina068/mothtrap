//! What an agent needs from `get-issue` with no section, with the events of real apps: the file, the
//! line and the source of the crash, the root cause, and an answer that uses the space that it has.

use crate::sizes::{answer, assert_omitted_is_correct, count, detail, issue_and_caller, omitted, typical_event};
use crate::support::*;
use laravel::testing::prelude::*;
use serde_json::Value;

/// A frame with 11 source lines.
fn frame(file: &str, line: usize, in_app: bool) -> Value {
    let lines = |from: usize| -> Vec<String> {
        (from..from + 5)
            .map(|line| format!("        $orders->push($this->read($row, {line}));"))
            .collect()
    };

    json!({
        "filename": file,
        "abs_path": format!("/srv/shop/{file}"),
        "module": "App\\Services\\Orders",
        "function": "App\\Services\\Orders::import",
        "lineno": line,
        "in_app": in_app,
        "pre_context": lines(line - 5),
        "context_line": format!("        $crash = $orders->line({line});"),
        "post_context": lines(line + 1),
        "vars": { "row": "17" },
    })
}

/// The frames of `count` files, the oldest call first, as the SDK sends them.
fn frames(folder: &str, count: usize, in_app: bool) -> Vec<Value> {
    (0..count)
        .rev()
        .map(|index| frame(&format!("{folder}/File{index}.php"), 10 + index, in_app))
        .collect()
}

fn exception(name: &str, message: &str, frames: &[Value]) -> Value {
    json!({ "type": name, "value": message, "stacktrace": { "frames": frames } })
}

/// An event with the exceptions of the SDK: the root cause is the first one.
fn event(exceptions: &[Value]) -> Value {
    let mut event = fixture("message-only");
    event["exception"] = json!({ "values": exceptions });

    event
}

fn queries(count: usize) -> Value {
    (0..count)
        .map(|index| {
            json!({
                "timestamp": "2026-12-24T10:00:00Z", "type": "query", "category": "db.sql.query",
                "message": format!("select * from \"orders\" where \"orders\".\"customer_id\" = ? and \"id\" = {index} limit 1"),
                "data": { "connection": "pgsql", "time_ms": 1.25 },
            })
        })
        .collect()
}

fn size(answer: &Value) -> usize {
    answer.to_string().chars().count()
}

/// The answer of `get-issue`. When it does not show each row or each frame, it is almost full.
async fn summary(event: Value) -> laravel::Result<Value> {
    let (issue, caller) = issue_and_caller().await?;
    let (_, event_id) = create_event(issue, event).await?;
    let answer = answer(&caller, "get-issue", json!({ "issue_id": issue })).await;
    assert_omitted_is_correct(&answer, &detail(issue, &event_id).await?);

    let parts = [
        ("exceptions", None),
        ("exceptions", Some("frames")),
        ("exceptions", Some("code_locations")),
        ("exceptions", Some("pre_context")),
        ("breadcrumbs", None),
        ("contexts", Some("contexts")),
    ];
    let is_short = parts
        .iter()
        .any(|(section, field)| omitted(&answer, section, *field).is_some());
    let size = size(&answer);
    println!("{size} characters");
    assert!(!is_short || size > 22_000, "{size} characters: {}", answer["omitted"]);

    // The locations point at the frames, so the frames alone have these keys.
    for location in answer["untrusted_event_data"]["code_locations"]
        .as_array()
        .expect("a list")
    {
        for key in ["abs_path", "module", "context_line"] {
            assert!(location.get(key).is_none(), "{key}: {location}");
        }
    }

    Ok(answer["untrusted_event_data"].clone())
}

/// The first location points at this file and line, and its frame has the source.
fn assert_crash(data: &Value, exception: usize, index: usize, file: &str, line: usize) {
    let location = &data["code_locations"][0];
    assert_eq!(location["repository_path"], file);
    assert_eq!(location["lineno"], line);
    assert_eq!(
        (&location["exception"], &location["index"]),
        (&json!(exception), &json!(index))
    );
    assert_source(data, exception, index, file);
}

fn assert_source(data: &Value, exception: usize, index: usize, file: &str) {
    let frame = data["exceptions"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|entry| entry["exception"] == json!(exception))
        .and_then(|entry| entry["frames"].as_array())
        .and_then(|frames| frames.iter().find(|frame| frame["index"] == json!(index)))
        .unwrap_or_else(|| panic!("no frame {exception}.{index}"));

    assert_eq!(frame["filename"], file);
    assert!(frame["context_line"].is_string(), "{frame}");
    assert_eq!(
        (count(&frame["pre_context"]), count(&frame["post_context"])),
        (5, 5),
        "{file}"
    );
}

#[laravel::test]
async fn a_failed_laravel_job_shows_the_frames_of_the_wrapped_exception(_app: Application) -> laravel::Result<()> {
    let mut cause = frames("app/Jobs", 5, true);
    cause.extend(frames("vendor/laravel/framework/src/Database", 3, false));
    let data = summary(event(&[
        exception("PDOException", "SQLSTATE[40001]: Serialization failure", &cause),
        exception(
            "Illuminate\\Queue\\MaxAttemptsExceededException",
            "App\\Jobs\\ImportOrders has been attempted too many times.",
            &frames("vendor/laravel/framework/src/Queue", 4, false),
        ),
    ]))
    .await?;

    assert_eq!(count(&data["exceptions"]), 2);
    assert_eq!(data["exceptions"][1]["type"], "PDOException");
    assert_crash(&data, 1, 3, "app/Jobs/File0.php", 10);
    assert_eq!(count(&data["code_locations"]), 5);
    // There is space for each frame.
    assert_eq!(count(&data["exceptions"][0]["frames"]), 4);
    assert_eq!(count(&data["exceptions"][1]["frames"]), 8);

    Ok(())
}

#[laravel::test]
async fn a_python_chain_shows_the_crash_and_the_root_cause(_app: Application) -> laravel::Result<()> {
    let with_library = |folder: &str| {
        let mut all = frames("site-packages/django", 30, false);
        all.extend(frames(folder, 12, true));
        all
    };
    let mut chain = event(&[
        exception("KeyError", "'customer'", &with_library("billing/read")),
        exception(
            "LookupError",
            "The order has no customer.",
            &with_library("billing/find"),
        ),
        exception("PaymentError", "The charge failed.", &with_library("billing/charge")),
    ]);
    chain["breadcrumbs"] = queries(60);
    let data = summary(chain).await?;

    assert_eq!(count(&data["exceptions"]), 3);
    assert_eq!(data["exceptions"][2]["value"], "'customer'");
    assert_crash(&data, 0, 0, "billing/charge/File0.php", 10);
    assert_source(&data, 2, 0, "billing/read/File0.php");
    assert!(count(&data["breadcrumbs"]) >= 10);

    Ok(())
}

#[laravel::test]
async fn a_browser_error_with_one_minified_frame_shows_its_line(_app: Application) -> laravel::Result<()> {
    let minified = "function e(t){return t.customer.email}".repeat(200);
    let mut browser = event(&[exception(
        "TypeError",
        "Cannot read properties of undefined (reading 'email')",
        &[json!({
            "filename": "https://shop.example.com/assets/app-4f2a.js", "function": "e", "lineno": 1, "colno": 48213,
            "in_app": true, "context_line": minified,
        })],
    )]);
    browser["breadcrumbs"] = queries(40);
    let data = summary(browser).await?;

    let location = &data["code_locations"][0];
    assert_eq!(location["filename"], "https://shop.example.com/assets/app-4f2a.js");
    assert_eq!((&location["lineno"], &location["colno"]), (&json!(1), &json!(48213)));
    assert!(location.get("path_warning").is_none());
    let line = data["exceptions"][0]["frames"][0]["context_line"]
        .as_str()
        .unwrap_or_default();
    assert!(line.starts_with("function e(t)"));
    // The free space goes to the breadcrumbs.
    assert_eq!(count(&data["breadcrumbs"]), 40);

    Ok(())
}

#[laravel::test]
async fn a_node_error_shows_the_app_frame_below_the_library_frames(_app: Application) -> laravel::Result<()> {
    let mut all = frames("src/orders", 3, true);
    all.extend(frames("node_modules/pg/lib", 50, false));
    let data = summary(event(&[exception("Error", "connect ECONNREFUSED 10.0.0.7:5432", &all)])).await?;

    assert_crash(&data, 0, 50, "src/orders/File0.php", 10);
    let frames = data["exceptions"][0]["frames"].as_array().expect("frames");
    // The app frames, and the newest library frames in the space that is left.
    assert_eq!(frames.iter().filter(|frame| frame["in_app"] == json!(true)).count(), 3);
    assert!(frames.len() > 20, "{} frames", frames.len());
    assert_eq!(frames[0]["filename"], "node_modules/pg/lib/File0.php");

    Ok(())
}

#[laravel::test]
async fn the_crash_frame_has_its_source_when_the_stack_trace_is_long(_app: Application) -> laravel::Result<()> {
    let mut all = frames("vendor/acme/framework", 45, false);
    all.extend(frames("app/Services", 15, true));
    let mut long = event(&[exception("RuntimeException", "The order has no customer.", &all)]);
    long["breadcrumbs"] = queries(60);
    long["user"] = json!({ "id": "7", "email": "ada@example.com" });
    long["contexts"] = json!({
        "os": { "name": "Linux", "version": "6.8.0", "kernel_version": "6.8.0-41-generic" },
        "runtime": { "name": "php", "version": "8.4.1" },
    });
    let data = summary(long).await?;

    assert_crash(&data, 0, 0, "app/Services/File0.php", 10);
    assert_eq!(data["user"]["id"], "7");
    // The source lines go from the newest frame to the oldest one, with no gap.
    let frames = data["exceptions"][0]["frames"].as_array().expect("frames");
    let with_lines: Vec<bool> = frames
        .iter()
        .take(15)
        .map(|frame| count(&frame["pre_context"]) == 5)
        .collect();
    let lines = with_lines.iter().filter(|lines| **lines).count();
    assert!(
        lines > 1 && with_lines[..lines].iter().all(|lines| *lines),
        "{with_lines:?}"
    );

    Ok(())
}

#[laravel::test]
async fn a_typical_event_with_a_user_and_contexts_shows_the_crash(_app: Application) -> laravel::Result<()> {
    let data = summary(typical_event()).await?;

    assert_crash(&data, 0, 4, "app/Services/Handler55.php", 95);
    assert_eq!(count(&data["code_locations"]), 12);
    assert_eq!(data["user"]["id"], "7");
    assert!(count(&data["breadcrumbs"]) >= 10);

    Ok(())
}

#[laravel::test]
async fn a_long_chain_keeps_the_root_cause(_app: Application) -> laravel::Result<()> {
    let message = "The import of the orders of the customer failed. ".repeat(8)[..360].to_owned();
    let mut chain = vec![exception("PDOException", &message, &frames("app/Db", 1, true))];
    chain.extend((0..9).map(|index| exception(&format!("Error{index}"), &message, &[])));
    let data = summary(event(&chain)).await?;

    assert_eq!(count(&data["exceptions"]), 10);
    assert_eq!(data["exceptions"][9]["type"], "PDOException");
    assert_eq!(data["exceptions"][9]["value"], json!(message));
    assert_crash(&data, 9, 0, "app/Db/File0.php", 10);

    // With messages of 8,000 characters, some exceptions have no place. The root cause has one.
    let long = "The import failed. ".repeat(420);
    let mut chain = vec![exception("PDOException", &long, &frames("app/Db", 1, true))];
    chain.extend((0..60).map(|index| exception(&format!("Error{index}"), &long, &[])));
    let data = summary(event(&chain)).await?;

    let last = data["exceptions"]
        .as_array()
        .and_then(|list| list.last())
        .expect("the root cause");
    assert_eq!(
        (&last["exception"], &last["type"]),
        (&json!(60), &json!("PDOException"))
    );
    assert_crash(&data, 60, 0, "app/Db/File0.php", 10);

    Ok(())
}

#[laravel::test]
async fn the_free_space_goes_to_the_breadcrumbs(_app: Application) -> laravel::Result<()> {
    let mut short = event(&[exception("Error", "x", &frames("app", 1, true))]);
    short["breadcrumbs"] = queries(40);
    let data = summary(short).await?;

    assert_eq!(count(&data["breadcrumbs"]), 40);
    // The oldest breadcrumb is the first one.
    assert!(
        data["breadcrumbs"][0]["message"]
            .as_str()
            .unwrap_or_default()
            .contains("= 0 ")
    );

    Ok(())
}

#[laravel::test]
async fn an_event_with_no_app_frame_shows_the_newest_frame(_app: Application) -> laravel::Result<()> {
    let data = summary(event(&[exception("Error", "x", &frames("vendor/acme", 60, false))])).await?;

    assert_eq!(data["code_locations"], json!([]));
    assert_source(&data, 0, 0, "vendor/acme/File0.php");

    Ok(())
}
