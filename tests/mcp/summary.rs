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
        ("breadcrumbs", Some("data")),
        ("contexts", Some("contexts")),
        ("contexts", Some("user")),
        ("contexts", Some("laravel")),
        ("contexts", Some("event.extra")),
        ("contexts", Some("event.sdk")),
        ("contexts", Some("event.source")),
        ("contexts", Some("event.modules")),
        ("tags", Some("event.tags")),
        ("tags", Some("tags")),
    ];
    let is_short = parts
        .iter()
        .any(|(section, field)| omitted(&answer, section, *field).is_some());
    let size = size(&answer);
    println!("{size} characters");
    assert!(!is_short || size > 22_000, "{size} characters: {}", answer["omitted"]);

    // A location has the source line only when its frame is not in the answer.
    let data = &answer["untrusted_event_data"];

    for location in data["code_locations"].as_array().expect("a list") {
        let has_frame = frame_of(data, &location["exception"], &location["index"]).is_some();
        assert_eq!(location["context_line"].is_null(), has_frame, "{location}");
        assert!(location.get("abs_path").is_none() && location.get("module").is_none());
    }

    Ok(answer["untrusted_event_data"].clone())
}

/// The frame that a location names.
fn frame_of<'v>(data: &'v Value, exception: &Value, index: &Value) -> Option<&'v Value> {
    let exceptions = data["exceptions"].as_array()?;
    let frames = &exceptions.iter().find(|entry| entry["exception"] == *exception)?["frames"];

    frames.as_array()?.iter().find(|frame| frame["index"] == *index)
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
    let frame =
        frame_of(data, &json!(exception), &json!(index)).unwrap_or_else(|| panic!("no frame {exception}.{index}"));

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
    let minified = format!("{}return t.customer.email;{}", "a=1;".repeat(180), "b=2;".repeat(70));
    let mut browser = event(&[exception(
        "TypeError",
        "Cannot read properties of undefined (reading 'email')",
        &[json!({
            "filename": "https://shop.example.com/assets/app-4f2a.js", "function": "e", "lineno": 1, "colno": 730,
            "in_app": true, "context_line": minified,
        })],
    )]);
    browser["breadcrumbs"] = queries(40);
    let data = summary(browser).await?;

    let location = &data["code_locations"][0];
    assert_eq!(location["filename"], "https://shop.example.com/assets/app-4f2a.js");
    assert_eq!((&location["lineno"], &location["colno"]), (&json!(1), &json!(730)));
    assert!(location.get("path_warning").is_none());
    let line = data["exceptions"][0]["frames"][0]["context_line"]
        .as_str()
        .unwrap_or_default();
    // Column 730 is in the middle of the line, so the start of the line has no value.
    assert!(line.contains("return t.customer.email;"), "{line}");
    assert!(line.starts_with('…') && line.chars().count() <= 300, "{line}");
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

/// The frames of the app are between the frames of the framework, as with middleware. When a frame
/// with its source lines replaces the frame with none, the free space must stay correct.
#[laravel::test]
async fn the_free_space_goes_to_the_source_lines(_app: Application) -> laravel::Result<()> {
    let line = "x".repeat(20);

    for (total, app_frames) in [(40, [(2, 20), (3, 18), (5, 20)]), (120, [(2, 25), (3, 25), (5, 20)])] {
        for (every, least) in app_frames {
            let frames: Vec<Value> = (0..total)
                .map(|index| {
                    let in_app = index % every == 0;
                    let file = format!("{}/F{index}.php", if in_app { "app/S" } else { "vendor/x" });

                    json!({
                        "filename": file, "abs_path": format!("/var/www/html/{file}"), "lineno": 40 + index,
                        "module": format!("App\\Services\\F{index}"), "in_app": in_app,
                        "function": format!("App\\Services\\F{index}::process"),
                        "pre_context": vec![&line; 5], "context_line": line, "post_context": vec![&line; 5],
                    })
                })
                .collect();
            let data = summary(event(&[exception("RuntimeException", &"a".repeat(3000), &frames)])).await?;
            let shown = data["exceptions"][0]["frames"].as_array().expect("the frames");
            let with_lines = shown.iter().filter(|frame| count(&frame["pre_context"]) > 0).count();

            println!(
                "{total} frames, app frame at each {every}: {} shown, {with_lines} with lines",
                shown.len()
            );
            assert!(
                with_lines >= least,
                "{total} {every}: {with_lines} frames have source lines"
            );
        }
    }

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

#[laravel::test]
async fn a_root_cause_in_a_library_does_not_hide_the_frame_below_it(_app: Application) -> laravel::Result<()> {
    let mut chain = event(&[
        exception("PgError", "deadlock detected", &frames("node_modules/pg", 20, false)),
        exception(
            "RepositoryException",
            "The order was not saved.",
            &frames("src/repository", 3, true),
        ),
        exception(
            "CheckoutException",
            "The checkout failed.",
            &frames("src/checkout", 20, true),
        ),
    ]);
    chain["breadcrumbs"] = queries(60);
    let data = summary(chain).await?;

    assert_eq!(data["exceptions"][2]["type"], "PgError");
    assert_crash(&data, 0, 0, "src/checkout/File0.php", 10);
    assert_source(&data, 1, 0, "src/repository/File0.php");

    Ok(())
}

#[laravel::test]
async fn a_location_with_no_frame_has_its_source_line(_app: Application) -> laravel::Result<()> {
    let mut all = frames("app", 60, true);
    for frame in &mut all {
        // The frame has the module, and the location does not have it.
        frame["module"] = json!("App\\Services\\Orders".repeat(9));
    }
    let mut long = event(&[exception("Error", "x", &all)]);
    long["breadcrumbs"] = queries(60);
    let data = summary(long).await?;

    // `summary` checks that each location with no frame has its line.
    let locations = data["code_locations"].as_array().expect("a list");
    assert!(locations.iter().any(|location| location["context_line"].is_string()));

    Ok(())
}

#[laravel::test]
async fn the_free_space_goes_to_the_user_and_the_event_data(_app: Application) -> laravel::Result<()> {
    let fields = |count: usize| -> Value {
        let fields = (0..count).map(|index| (format!("field_{index}"), json!("v".repeat(120))));

        Value::Object(fields.collect())
    };
    let mut wide = event(&[exception("Error", "x", &frames("app", 1, true))]);
    wide["tags"] = fields(20);
    wide["extra"] = fields(12);
    wide["user"] = fields(12);
    wide["modules"] = fields(12);
    wide["contexts"] = json!({ "a": fields(6), "b": fields(6), "trace": fields(6) });
    let data = summary(wide).await?;

    assert_eq!(count(&data["event"]["tags"]), 20);
    assert_eq!(count(&data["event"]["extra"]), 12);
    assert_eq!(count(&data["event"]["modules"]), 12);
    assert_eq!(count(&data["user"]), 12);
    assert_eq!(count(&data["contexts"]), 3);

    Ok(())
}

#[laravel::test]
async fn a_message_with_no_exception_is_complete(_app: Application) -> laravel::Result<()> {
    let text = "The import of the orders failed. ".repeat(240);
    let mut message = fixture("message-only");
    message["message"] = json!({ "message": "The import of %s failed.", "formatted": text });
    message["breadcrumbs"] = queries(80);
    let data = summary(message).await?;

    assert_eq!(data["event"]["message"], json!(text));
    assert!(count(&data["breadcrumbs"]) >= 20);

    Ok(())
}

#[laravel::test]
async fn the_runtime_comes_before_the_source_lines(_app: Application) -> laravel::Result<()> {
    let mut typical = typical_event();
    typical["contexts"] = json!({
        "trace": { "trace_id": "a".repeat(32), "data": "x".repeat(250) },
        "os": { "name": "Linux", "version": "6.8.0" },
        "runtime": { "name": "php", "version": "8.4.1" },
        "browser": { "name": "Firefox", "version": "146.0" },
        "device": { "family": "Desktop" },
    });
    let data = summary(typical).await?;

    assert_eq!(data["contexts"]["os"]["name"], "Linux");
    assert_eq!(data["contexts"]["runtime"]["version"], "8.4.1");
    assert_eq!(data["contexts"]["browser"]["name"], "Firefox");
    assert_eq!(data["contexts"]["device"]["family"], "Desktop");

    Ok(())
}

#[laravel::test]
async fn an_event_shows_the_browser_the_system_and_the_device(_app: Application) -> laravel::Result<()> {
    let mut event = fixture("message-only");
    event["request"] = json!({ "headers": {
        "User-Agent": "Mozilla/5.0 (iPhone; CPU iPhone OS 18_2 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/18.2 Mobile/15E148 Safari/604.1",
    } });
    let data = summary(event).await?;

    assert_eq!(
        data["event"]["client"],
        json!({ "browser": "Safari 18", "os": "iOS 18.2", "device": "iPhone" })
    );

    Ok(())
}
