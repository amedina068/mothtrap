//! The size of the answers of the product tools, with a typical event and with the largest text.

use crate::support::*;
use app::mcp::{Caller, ToolOutput, product};
use app::models::{Event, Issue, IssueId, Role};
use app::queries::issue_detail;
use app::services::api_tokens;
use laravel::db::{self, col, values};
use laravel::prelude::*;
use laravel::testing::prelude::*;
use serde_json::{Map, Value};

const MAX_CHARS: usize = 24_000;

/// An event of a framework app: 60 frames (12 of the app), each with 11 source lines and 6
/// variables, and 60 breadcrumbs with SQL.
pub(crate) fn typical_event() -> Value {
    let frames: Vec<Value> = (0..60)
        .map(|index| {
            let in_app = index % 5 == 0;
            let folder = if in_app { "app/Services" } else { "vendor/acme/framework/src/Pipeline" };
            let line = format!("        return $this->handler{index}->process($request, fn ($next) => $next($request));");

            json!({
                "filename": format!("{folder}/Handler{index}.php"),
                "abs_path": format!("/var/www/html/{folder}/Handler{index}.php"),
                "module": format!("App\\Services\\Handler{index}"),
                "function": format!("App\\Services\\Handler{index}::process"),
                "lineno": 40 + index,
                "in_app": in_app,
                "pre_context": vec![line.clone(); 5],
                "context_line": line,
                "post_context": vec![line; 5],
                "vars": { "request": "Illuminate\\Http\\Request", "next": "Closure", "id": index, "email": "[Filtered]" },
            })
        })
        .collect();
    let breadcrumbs: Vec<Value> = (0..60)
        .map(|index| {
            json!({
                "timestamp": "2026-12-24T10:00:00Z",
                "type": "query",
                "category": "db.sql.query",
                "level": "info",
                "message": format!("select * from \"orders\" where \"orders\".\"customer_id\" = ? and \"orders\".\"id\" = {index} limit 1"),
                "data": { "connection": "pgsql", "time_ms": 1.25 },
            })
        })
        .collect();
    let mut event = fixture("message-only");
    event["exception"] = json!({ "values": [{
        "type": "RuntimeException",
        "value": "Invoice 1042 has no customer email.",
        "stacktrace": { "frames": frames },
    }] });
    event["breadcrumbs"] = json!(breadcrumbs);
    event["request"] = json!({
        "method": "POST",
        "url": "https://shop.example.com/checkout",
        "headers": { "Accept": "application/json", "User-Agent": "Mozilla/5.0 (X11; Linux x86_64)" },
        "data": { "cart": 7 },
    });
    event["user"] = json!({ "id": "7", "email": "ada@example.com" });
    event["contexts"] = json!({
        "os": { "name": "Linux", "version": "6.8.0", "kernel_version": "6.8.0-41-generic" },
        "runtime": { "name": "php", "version": "8.4.1" },
    });

    event
}

/// An issue and a caller that can read and change it.
pub(crate) async fn issue_and_caller() -> laravel::Result<(IssueId, Caller)> {
    let (user, _, project) = workspace(Role::Owner).await?;
    let issue = create_issue(project.id, NewIssue::default()).await?;
    let abilities = ["issues:read".to_owned(), "issues:write".to_owned()];
    let token = api_tokens::create_token(&user, "agent", &abilities, None)
        .await?
        .expect("a valid token request")
        .plain_text;

    Ok((
        issue,
        Caller::http(api_tokens::authenticate(&token).await?.expect("the token works")),
    ))
}

pub(crate) async fn output(caller: &Caller, tool: &str, arguments: Value) -> ToolOutput {
    product::call(caller, tool, arguments.as_object().expect("an object")).await
}

/// The answer of the tool. Each answer has at most 24,000 characters of JSON.
pub(crate) async fn answer(caller: &Caller, tool: &str, arguments: Value) -> Value {
    let output = output(caller, tool, arguments.clone()).await;
    let ToolOutput::Structured(answer) = output else {
        panic!("{tool} {arguments}: {output:?}");
    };
    let size = answer.to_string().chars().count();
    assert!(size <= MAX_CHARS, "{tool} {arguments}: {size} characters");

    answer
}

/// Each part of a section, from the first to the last.
async fn parts(caller: &Caller, event_id: &str, section: &str) -> Vec<Value> {
    let mut parts = Vec::new();
    let mut offset = 0;

    loop {
        let arguments = json!({ "event_id": event_id, "section": section, "offset": offset });
        let part = answer(caller, "get-event", arguments).await;
        let next = part["next_offset"].as_u64();
        parts.push(part);

        match next {
            Some(next) => {
                assert!(next > offset, "{section}: {next}");
                offset = next;
            }
            None => return parts,
        }
    }
}

/// Adds the second object to the first one. A list goes to the end of the list.
fn merge(into: &mut Map<String, Value>, from: &Map<String, Value>) {
    for (key, value) in from {
        match (into.get_mut(key), value) {
            (Some(Value::Object(into)), Value::Object(from)) => merge(into, from),
            (Some(Value::Array(into)), Value::Array(from)) => {
                for item in from {
                    let same = into
                        .iter_mut()
                        .find(|old| item.get("exception").is_some() && old["exception"] == item["exception"]);

                    match (same, item) {
                        (Some(Value::Object(old)), Value::Object(item)) => merge(old, item),
                        _ => into.push(item.clone()),
                    }
                }
            }
            _ => {
                into.insert(key.clone(), value.clone());
            }
        }
    }
}

async fn whole(caller: &Caller, event_id: &str, section: &str) -> Value {
    let mut data = Map::new();

    for part in parts(caller, event_id, section).await {
        assert!(part.get("truncated").is_none(), "{section}: {}", part["truncated"]);
        merge(&mut data, part["untrusted_event_data"].as_object().expect("an object"));
    }

    Value::Object(data)
}

/// The value of `issue_detail::for_issue`: everything that Mothtrap knows about the event.
pub(crate) async fn detail(issue: IssueId, event_id: &str) -> laravel::Result<Value> {
    let issue = Issue::find(issue).await?.expect("the issue");
    let event = issue_detail::selected_event(&issue, event_id).await?;

    issue_detail::for_issue(&issue, Some(event)).await
}

pub(crate) fn count(value: &Value) -> usize {
    value
        .as_array()
        .map(Vec::len)
        .or_else(|| value.as_object().map(Map::len))
        .unwrap_or(0)
}

/// The entry of `omitted` for the section and the first field.
pub(crate) fn omitted<'v>(answer: &'v Value, section: &str, field: Option<&str>) -> Option<&'v Value> {
    answer["omitted"].as_array()?.iter().find(|entry| {
        entry["section"] == json!(section) && entry.get("fields").and_then(|fields| fields[0].as_str()) == field
    })
}

/// The counts of `omitted` are the counts of the event, and each entry says how to read the rest.
pub(crate) fn assert_omitted_is_correct(answer: &Value, detail: &Value) {
    let shown = &answer["untrusted_event_data"];
    let entry = |section: &str, field: Option<&str>| {
        omitted(answer, section, field).map(|entry| (entry["shown"].as_u64(), entry["total"].as_u64()))
    };
    let expected = |shown: usize, total: usize| (shown < total).then_some((Some(shown as u64), Some(total as u64)));
    let empty = Vec::new();
    let all = |value: &Value, key: &str| -> usize {
        value["exceptions"]
            .as_array()
            .unwrap_or(&empty)
            .iter()
            .map(|exception| count(&exception[key]))
            .sum()
    };
    // A wrapper and its cause can have the same frame. The locations have it one time.
    let locations = |value: &Value| {
        value["exceptions"]
            .as_array()
            .unwrap_or(&empty)
            .iter()
            .flat_map(|exception| exception["frames"].as_array().unwrap_or(&empty))
            .filter(|frame| frame["in_app"] == json!(true))
            .map(|frame| ["filename", "abs_path", "lineno", "colno", "function"].map(|key| frame[key].to_string()))
            .collect::<std::collections::BTreeSet<_>>()
            .len()
    };

    for (section, key) in [("breadcrumbs", "breadcrumbs"), ("exceptions", "exceptions")] {
        assert_eq!(
            entry(section, None),
            expected(count(&shown[key]), count(&detail[key])),
            "{section}"
        );
    }

    assert_eq!(
        entry("exceptions", Some("frames")),
        expected(all(shown, "frames"), all(detail, "frames"))
    );
    assert_eq!(
        entry("exceptions", Some("raw_frames")),
        expected(0, all(detail, "raw_frames"))
    );
    assert_eq!(
        entry("exceptions", Some("code_locations")),
        expected(count(&shown["code_locations"]), locations(detail))
    );
    assert_eq!(
        entry("tags", Some("tags")),
        expected(count(&shown["tags"]), count(&detail["tags"]))
    );
    assert_eq!(
        entry("contexts", Some("contexts")),
        expected(count(&shown["contexts"]), count(&detail["contexts"]))
    );

    for entry in answer["omitted"].as_array().unwrap_or(&empty) {
        let how = entry["how"].as_str().unwrap_or_default();
        let section = entry["section"].as_str().unwrap_or_default();
        assert!(
            how.contains(&format!("section {section}")) || how.contains("/api/v1/"),
            "{entry}"
        );
    }

    // A field that the answer does not have at all is in `omitted`.
    for (place, section) in [("event", "event."), ("request", "")] {
        for (key, value) in detail[place].as_object().into_iter().flatten() {
            let named = answer["omitted"].as_array().unwrap_or(&empty).iter().any(|entry| {
                entry["fields"]
                    .as_array()
                    .is_some_and(|fields| fields.contains(&json!(format!("{section}{key}"))))
            });
            assert!(
                shown[place].get(key).is_some() || named,
                "{place}.{key} disappeared: {value}"
            );
        }
    }
}

#[laravel::test]
async fn a_typical_issue_is_at_most_24000_characters(_app: Application) -> laravel::Result<()> {
    let (issue, caller) = issue_and_caller().await?;
    let (_, event_id) = create_event(issue, typical_event()).await?;
    let output = output(&caller, "get-issue", json!({ "issue_id": issue })).await;
    let ToolOutput::Structured(answer) = output else {
        panic!("a result: {output:?}");
    };
    let size = answer.to_string().chars().count();
    println!("get-issue of a typical event: {size} characters");

    assert!(size <= MAX_CHARS, "{size} characters");

    // The agent sees each frame of the app, and the lines around the first ones.
    let data = &answer["untrusted_event_data"];
    let frames = data["exceptions"][0]["frames"].as_array().expect("frames");
    let in_app: Vec<&Value> = frames.iter().filter(|frame| frame["in_app"] == json!(true)).collect();
    assert_eq!(in_app.len(), 12);
    assert_eq!(count(&in_app[0]["pre_context"]), 5);
    assert_eq!(count(&data["code_locations"]), 12);
    let breadcrumbs = data["breadcrumbs"].as_array().expect("breadcrumbs");
    assert!(breadcrumbs.len() >= 10, "{} breadcrumbs", breadcrumbs.len());
    // The newest breadcrumb is the last one.
    assert!(
        breadcrumbs[breadcrumbs.len() - 1]["message"]
            .as_str()
            .unwrap_or_default()
            .contains("= 59 ")
    );
    assert!(answer.get("truncated").is_none(), "{}", answer["truncated"]);
    assert_omitted_is_correct(&answer, &detail(issue, &event_id).await?);

    Ok(())
}

/// Events with the longest and the strangest data. The ingest cuts some of these texts, but a limit
/// of the ingest can change.
fn hostile_events() -> Vec<(&'static str, Value)> {
    let quotes = "\"\\\n".repeat(2000);
    let controls = "\u{1}\u{1b}\u{202E}".repeat(3000);
    let long = "x".repeat(1_000_000);
    let frame = |text: &str| {
        json!({
            "filename": text, "abs_path": text, "module": text, "function": text, "lineno": 7, "in_app": true,
            "pre_context": vec![text; 5], "context_line": text, "post_context": vec![text; 5],
            "vars": { "a": text, "b": { "c": [text, text] } },
        })
    };
    let base = |values: Value| {
        let mut event = fixture("message-only");
        event["exception"] = json!({ "values": values });
        event
    };
    let exception = |text: &str, frames: usize| {
        json!({
            "type": text, "value": text, "module": text, "mechanism": { "type": text, "data": { "a": text } },
            "stacktrace": { "frames": vec![frame(text); frames] },
            "raw_stacktrace": { "frames": vec![frame(text); 3] },
        })
    };
    let mut with_long_text = base(json!([exception("short", 2)]));
    with_long_text["exception"]["values"][0]["value"] = json!(long);
    let mut with_long_variable = base(json!([exception("short", 2)]));
    with_long_variable["exception"]["values"][0]["stacktrace"]["frames"][1]["vars"]["a"] = json!(long);
    let mut everything = base(json!([
        exception(&quotes, 5),
        exception(&quotes, 5),
        exception(&quotes, 5)
    ]));
    let keys: Map<String, Value> = (0..300)
        .map(|index| (format!("{index}{}", "k".repeat(300)), json!("\"\\\n".repeat(200))))
        .collect();
    for key in ["contexts", "extra", "tags", "modules", "sdk", "source", "user"] {
        everything[key] = json!(keys);
    }
    everything["request"] = json!({
        "method": quotes, "url": quotes, "query_string": "a=b&".repeat(3000), "headers": keys, "cookies": keys,
        "data": quotes, "env": keys,
    });
    everything["breadcrumbs"] = json!(vec![
        json!({ "message": quotes, "category": quotes, "data": { "a": quotes } });
        100
    ]);
    for key in ["transaction", "server_name", "logger", "dist"] {
        everything[key] = json!(quotes);
    }
    everything["fingerprint"] = json!(vec![quotes.clone(); 20]);
    everything["message"] = json!({ "message": quotes, "formatted": quotes });

    vec![
        ("no exception", fixture("message-only")),
        ("an empty event", json!({})),
        ("3 exceptions", base(json!(vec![exception("short", 20); 3]))),
        ("30 exceptions", base(json!(vec![exception("short", 2); 30]))),
        ("250 long frames", base(json!([exception(&"y".repeat(1000), 250)]))),
        ("quotes", base(json!([exception(&quotes, 60)]))),
        ("control characters", base(json!([exception(&controls, 12)]))),
        ("a text of 1 MB", with_long_text),
        ("a variable of 1 MB", with_long_variable),
        ("everything", everything),
    ]
}

#[laravel::test]
async fn no_event_makes_an_answer_of_more_than_24000_characters(_app: Application) -> laravel::Result<()> {
    let (issue, caller) = issue_and_caller().await?;
    db::table("issues")
        .filter(col("id").eq(issue))
        .update(values! { title: "\"".repeat(1024), culprit: "\\".repeat(1024), last_release: "\"".repeat(200) })
        .await?;

    for index in 0..12 {
        let body = format!("{index} {}", "\"\n".repeat(4000));
        answer(&caller, "comment-issue", json!({ "issue_id": issue, "body": "short" })).await;
        db::table("issue_comments").update(values! { body: body }).await?;
    }

    for (name, event) in hostile_events() {
        let (_, event_id) = create_event(issue, event).await?;
        let started = std::time::Instant::now();
        let summary = answer(&caller, "get-issue", json!({ "issue_id": issue, "event_id": event_id })).await;
        assert_omitted_is_correct(&summary, &detail(issue, &event_id).await?);

        for section in ["exceptions", "breadcrumbs", "request", "contexts", "tags", "activity"] {
            let mut offset = 0;

            // The first parts are enough: each part has the same limit.
            for _ in 0..4 {
                let arguments = json!({ "event_id": event_id, "section": section, "offset": offset });
                let part = answer(&caller, "get-event", arguments).await;

                match part["next_offset"].as_u64() {
                    Some(next) => {
                        assert!(next > offset, "{name}: {section}");
                        offset = next;
                    }
                    None => break,
                }
            }
        }

        // A quadratic cut of 1 MB needs hours.
        assert!(started.elapsed().as_secs() < 300, "{name}: {:?}", started.elapsed());
    }

    Ok(())
}

/// The frames of the summary have no `vars`, so the test compares the value of each key.
fn without_position(exceptions: &Value) -> Vec<Value> {
    let mut exceptions = exceptions.as_array().cloned().unwrap_or_default();

    for exception in &mut exceptions {
        let map = exception.as_object_mut().expect("an object");
        map.remove("exception");

        for key in ["frames", "raw_frames"] {
            for (index, frame) in map
                .get_mut(key)
                .and_then(Value::as_array_mut)
                .into_iter()
                .flatten()
                .enumerate()
            {
                let position = frame.as_object_mut().expect("a frame").remove("index");
                assert_eq!(position, Some(json!(index)));
            }
        }
    }

    exceptions
}

#[laravel::test]
async fn the_parts_of_the_sections_are_the_whole_event(_app: Application) -> laravel::Result<()> {
    let (issue, caller) = issue_and_caller().await?;
    let mut event = typical_event();
    let exception = event["exception"]["values"][0].clone();
    let mut cause = exception.clone();
    cause["type"] = json!("PDOException");
    cause["raw_stacktrace"] = cause["stacktrace"].clone();
    event["exception"]["values"] = json!([cause, exception]);
    let big: Map<String, Value> = (0..200)
        .map(|index| {
            let value = json!({ "text": "z".repeat(100), "n": index, "none": null, "list": [1, { "a": [] }] });
            (format!("key {index}"), value)
        })
        .collect();
    event["contexts"] = json!({ "os": { "name": "Linux" }, "big": big });
    event["extra"] = json!(big);
    event["user"] = json!({ "id": "7", "email": "ada@example.com" });
    event["request"]["data"] = json!({ "form": big, "note": "z".repeat(9000) });
    event["request"]["query_string"] = json!("a=1&b=2");
    event["tags"] = json!({ "team": "billing" });
    let (_, event_id) = create_event(issue, event).await?;
    let stored = detail(issue, &event_id).await?;

    assert!(parts(&caller, &event_id, "exceptions").await.len() > 3);
    let data = whole(&caller, &event_id, "exceptions").await;
    let mut expected = stored["exceptions"].clone();
    expected[0].as_object_mut().expect("an object").remove("raw_frames");
    assert_eq!(json!(without_position(&data["exceptions"])), expected);

    let data = whole(&caller, &event_id, "breadcrumbs").await;
    assert_eq!(data["breadcrumbs"], stored["breadcrumbs"]);

    let data = whole(&caller, &event_id, "request").await;
    assert_same("request", &data["request"], &stored["request"]);

    let data = whole(&caller, &event_id, "contexts").await;
    assert_same("contexts", &data["contexts"], &stored["contexts"]);
    assert_same("extra", &data["event"]["extra"], &stored["event"]["extra"]);
    assert_eq!(data["user"], stored["user"]);

    let data = whole(&caller, &event_id, "tags").await;
    assert_eq!(data["tags"], stored["tags"]);
    assert_eq!(data["event"]["tags"], json!({ "team": "billing" }));

    Ok(())
}

/// The part has each value of the event. A long list shows as an object with its positions.
fn assert_same(path: &str, part: &Value, stored: &Value) {
    match (part, stored) {
        (Value::Object(part), Value::Object(stored)) => {
            assert_eq!(part.len(), stored.len(), "{path}");

            for (key, value) in stored {
                assert_same(&format!("{path}.{key}"), &part[key], value);
            }
        }
        (part, stored) => assert_eq!(part, stored, "{path}"),
    }
}

#[laravel::test]
async fn an_agent_can_read_the_comments_that_it_writes(_app: Application) -> laravel::Result<()> {
    let (issue, caller) = issue_and_caller().await?;
    let (_, event_id) = create_event(issue, fixture("message-only")).await?;

    for index in 0..15 {
        answer(
            &caller,
            "comment-issue",
            json!({ "issue_id": issue, "body": format!("Comment {index}") }),
        )
        .await;
    }
    answer(&caller, "resolve-issue", json!({ "issue_id": issue })).await;

    let issue_answer = answer(&caller, "get-issue", json!({ "issue_id": issue })).await;
    let data = &issue_answer["untrusted_event_data"];
    assert_eq!(count(&data["comments"]), 10);
    assert_eq!(data["comments"][0]["body"], "Comment 5");
    assert_eq!(data["comments"][9]["body"], "Comment 14");
    assert!(data["comments"][9]["user"]["name"].is_string());
    assert_eq!(count(&data["activity"]), 1);
    let entry = omitted(&issue_answer, "activity", None).expect("5 comments are not in the answer");
    assert_eq!((&entry["shown"], &entry["total"]), (&json!(11), &json!(16)));

    let all = whole(&caller, &event_id, "activity").await;
    let bodies: Vec<String> = all["comments"]
        .as_array()
        .expect("comments")
        .iter()
        .map(|comment| comment["body"].as_str().unwrap_or_default().to_owned())
        .collect();
    assert_eq!(
        bodies,
        (0..15).map(|index| format!("Comment {index}")).collect::<Vec<_>>()
    );
    assert_eq!(count(&all["activity"]), 1);

    // An issue with no stored event still has its comments.
    Event::query().filter(Event::issue_id.eq(issue)).delete().await?;
    let part = answer(
        &caller,
        "get-issue",
        json!({ "issue_id": issue, "section": "activity" }),
    )
    .await;
    assert_eq!(part["total"], 16);

    Ok(())
}

#[laravel::test]
async fn a_wrong_section_or_offset_is_an_error(_app: Application) -> laravel::Result<()> {
    let (issue, caller) = issue_and_caller().await?;
    create_event(issue, typical_event()).await?;

    for (arguments, message) in [
        (
            json!({ "section": "frames" }),
            "The selected section is invalid. Use one of: exceptions, breadcrumbs, request, contexts, tags, activity.",
        ),
        (json!({ "offset": 5 }), "The offset field needs the section field."),
        (
            json!({ "section": "breadcrumbs", "offset": 60 }),
            "The section breadcrumbs has 60 items, so the last offset is 59.",
        ),
        (
            json!({ "section": "activity", "offset": 1 }),
            "The section activity has 0 items, so the only offset is 0.",
        ),
    ] {
        let mut arguments = arguments;
        arguments["issue_id"] = json!(issue);
        let ToolOutput::Error(text) = output(&caller, "get-issue", arguments).await else {
            panic!("an error: {message}");
        };
        let error: Value = serde_json::from_str(&text).expect("JSON");
        assert_eq!(error["error"]["message"], message);
    }

    Ok(())
}

#[laravel::test]
async fn a_page_of_events_with_long_texts_is_at_most_24000_characters(_app: Application) -> laravel::Result<()> {
    let (issue, caller) = issue_and_caller().await?;
    let mut event = fixture("message-only");
    event["message"] = json!({ "formatted": "\"\\".repeat(4000) });
    let release = "\"".repeat(200);

    for _ in 0..50 {
        create_event_in(issue, event.clone(), Some(&"\"".repeat(64)), Some(&release)).await?;
    }
    db::table("events")
        .update(values! { user_id: "\"".repeat(128) })
        .await?;

    let list = answer(&caller, "list-events", json!({ "issue_id": issue, "per_page": 50 })).await;

    assert_eq!(count(&list["data"]), 50);
    assert_eq!(list["truncated"]["texts"], 200);

    Ok(())
}

#[laravel::test]
async fn a_path_that_leaves_the_repository_has_a_warning(_app: Application) -> laravel::Result<()> {
    let (issue, caller) = issue_and_caller().await?;
    let mut event = fixture("message-only");
    event["exception"] = json!({ "values": [{
        "type": "Error",
        "value": "x",
        "stacktrace": { "frames": [
            { "filename": "app/Pay.php", "abs_path": "/srv/shop/app/Pay.php", "lineno": 4, "in_app": true },
            { "filename": "../../.ssh/id_rsa", "lineno": 1, "in_app": true },
        ] },
    }] });
    create_event(issue, event).await?;

    let answer = answer(&caller, "get-issue", json!({ "issue_id": issue })).await;
    let locations = &answer["untrusted_event_data"]["code_locations"];

    assert_eq!(locations[0]["filename"], "../../.ssh/id_rsa");
    assert!(locations[0]["path_warning"].is_string());
    assert!(locations[0].get("repository_path").is_none());
    assert_eq!(locations[1]["repository_path"], "app/Pay.php");
    assert!(locations[1].get("path_warning").is_none());

    Ok(())
}
