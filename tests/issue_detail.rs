//! The issue page: the detail of an event, the counts poll, the chart, the activity and the
//! access rules. Ported from `IssueDetailTest`, `IssueChartsTest` and `IssuePagesTest` (php-final).

mod support;

use app::models::{IssueActivity, IssueId, ProjectId, Role, UserId};
use app::queries::issue_detail;
use app::support::utc;
use laravel::db::{self, col, values};
use laravel::model::create;
use laravel::testing::prelude::*;
use laravel::time::Timestamp;
use serde_json::Value;
use support::*;

fn page_url(project_id: ProjectId, issue_id: IssueId) -> String {
    format!("/projects/{project_id}/issues/{issue_id}")
}

/// A read of a stored event builds at most `MAX_VALUES` of its values, so one event cannot use all
/// the memory of the server. The page says how many values it does not show. The stored event stays
/// complete.
#[laravel::test]
async fn a_very_large_event_shows_in_part_with_a_notice(app: Application) -> laravel::Result<()> {
    let (user, _, project) = workspace(Role::Member).await?;
    let issue = create_issue(project.id, NewIssue::default()).await?;
    let url = page_url(project.id, issue);
    let normal = create_event(issue, fixture("laravel-queue-job")).await?.1;
    let mut payload = fixture("laravel-queue-job");
    payload["extra"] = json!({ "numbers": vec![1; 400_000], "after": "kept" });
    let large = create_event(issue, payload).await?.1;

    app.get(format!("{url}?event={normal}"))
        .acting_as(&user)
        .await
        .assert_ok()
        .assert_inertia()
        .missing("detail.event.omitted_values");
    app.get(format!("{url}?event={large}"))
        .acting_as(&user)
        .await
        .assert_ok()
        .assert_inertia()
        .equals("detail.event.omitted_values", 390_000)
        .has_count("detail.event.extra.numbers", 10_001)
        .equals("detail.event.extra.numbers.10000", "390000 more items are not shown")
        .equals("detail.event.extra.after", "kept")
        .equals(
            "detail.exceptions.0.frames.0.function",
            "App\\Services\\InvoiceMailer::send",
        );
    let stored: i64 = db::table("events")
        .filter(col("event_id").eq(large.parse::<laravel::str::Uuid>().expect("a uuid")))
        .value("payload_size")
        .await?
        .expect("the event");
    assert!(stored > 800_000, "{stored}");

    Ok(())
}

/// The rows of the tags of an event, as a version with no limit wrote them.
async fn add_tags(event: i64, tags: impl Iterator<Item = (String, String)>) -> laravel::Result<()> {
    let (project, issue): (ProjectId, IssueId) = db::table("events")
        .select(["project_id", "issue_id"])
        .filter(col("id").eq(event))
        .first()
        .await?
        .expect("the event");
    let rows: Vec<db::Values> = tags
        .map(|(key, value)| {
            values! { event_id: event, project_id: project, issue_id: issue, key: key, value: value }
        })
        .collect();
    for chunk in rows.chunks(500) {
        db::table("event_tags").insert(chunk.to_vec()).await?;
    }

    Ok(())
}

/// An old event can have thousands of tags. The page shows a part, and says how many it does not
/// show.
#[laravel::test]
async fn the_page_has_at_most_100_tag_keys_and_says_how_many_more(app: Application) -> laravel::Result<()> {
    let (user, _, project) = workspace(Role::Member).await?;
    let issue = create_issue(project.id, NewIssue::default()).await?;
    let mut payload = fixture("message-only");
    payload["tags"] = (0..3_000)
        .map(|n| (format!("k{n}"), json!("v")))
        .collect::<serde_json::Map<_, _>>()
        .into();
    let (hostile, hostile_id) = create_event(issue, payload).await?;
    add_tags(hostile, (0..3_000).map(|n| (format!("k{n}"), "v".to_owned()))).await?;
    // Usual tags, on more events than the hostile ones. The last letters keep them after `k`.
    for n in 0..8 {
        let (event, _) = create_event(issue, fixture("message-only")).await?;
        add_tag(event, "zone", if n == 0 { "rare" } else { "north" }).await?;
        // The bytes give the order of values with the same count, also on Postgres.
        add_tag(event, "zoom", ["a", "B", "c", "D", "e", "F", "g", "H"][n]).await?;
    }
    let url = page_url(project.id, issue);

    let page = app.get(format!("{url}?event={hostile_id}")).acting_as(&user).await;
    let page = page.assert_ok().assert_inertia();
    let detail = page.prop("detail").expect("the detail").clone();
    let tags = detail["tags"].as_array().expect("the tags");
    let tag = |key: &str| tags.iter().find(|tag| tag["key"] == key).expect("the tag").clone();

    // The environment and the release of the event columns are always there.
    assert_eq!(tags.len(), issue_detail::TAG_KEYS as usize + 2);
    // The page reads 200 tags of the hostile event.
    assert_eq!(detail["omitted_tags"], 102);
    assert_eq!(tag("zone")["total"], 8);
    assert_eq!(
        tag("zone")["values"],
        json!([
            { "value": "north", "count": 7, "share": 0.875 },
            { "value": "rare", "count": 1, "share": 0.125 },
        ])
    );
    assert_eq!(tag("zoom")["total"], 8);
    let zoom = tag("zoom");
    let values = zoom["values"].as_array().expect("the values");
    let values: Vec<&str> = values
        .iter()
        .map(|row| row["value"].as_str().expect("a value"))
        .collect();
    assert_eq!(values, ["B", "D", "F", "H", "a"]);
    let keys: Vec<&str> = tags.iter().map(|tag| tag["key"].as_str().expect("a key")).collect();
    assert!(keys.is_sorted(), "{keys:?}");
    // The event has 200 tags and a note.
    let event_tags = detail["event"]["tags"].as_object().expect("the tags of the event");
    assert_eq!(event_tags.len(), 201);
    assert_eq!(event_tags["[not shown]"], "2800 more items are not shown");
    assert_eq!(detail["event"]["omitted_values"], 2_800);

    Ok(())
}

/// Long tags cost time in the sort of the database, so the summary stops after 50,000 tags. It reads
/// the newest events first.
#[laravel::test]
async fn the_tag_summary_reads_at_most_50_000_tags_of_the_newest_events(app: Application) -> laravel::Result<()> {
    let (user, _, project) = workspace(Role::Member).await?;
    let issue = create_issue(project.id, NewIssue::default()).await?;
    let start = laravel::now().timestamp().as_second() - 1_000;
    for n in 0..300 {
        let (event, _) = create_event(issue, fixture("message-only")).await?;
        let received = utc::civil(Timestamp::from_second(start + n)?);
        db::table("events")
            .filter(col("id").eq(event))
            .update(values! { received_at: received })
            .await?;
        let age = if n < 50 { "old" } else { "new" };
        add_tags(event, (0..200).map(|key| (format!("k{key}"), age.to_owned()))).await?;
    }

    let page = app.get(page_url(project.id, issue)).acting_as(&user).await;
    let page = page.assert_ok().assert_inertia();
    let detail = page.prop("detail").expect("the detail");
    let tags = detail["tags"].as_array().expect("the tags");
    let sent: Vec<&Value> = tags
        .iter()
        .filter(|tag| tag["key"].as_str().is_some_and(|key| key.starts_with('k')))
        .collect();

    assert_eq!(sent.len(), 100);
    for tag in sent {
        assert_eq!(tag["total"], 250, "{tag}");
        assert_eq!(tag["values"][0]["value"], "new", "{tag}");
    }

    Ok(())
}

#[laravel::test]
async fn the_page_with_the_latest_and_a_selected_event(app: Application) -> laravel::Result<()> {
    let (user, _, project) = workspace(Role::Member).await?;
    let issue = create_issue(project.id, NewIssue::default()).await?;
    let (_, older) = create_event(issue, fixture("laravel-queue-job")).await?;
    let (_, latest) = create_event(issue, fixture("message-only")).await?;
    let url = page_url(project.id, issue);

    let page = app.get(&url).acting_as(&user).await.assert_ok().assert_inertia();
    page.component("issues/Show")
        .equals("detail.event.event_id", latest.clone())
        .equals("detail.navigation.older", older.clone())
        .equals("detail.navigation.newer", json!(null))
        .equals("detail.navigation.oldest", older.clone())
        .equals("detail.navigation.latest", latest.clone())
        .equals("can.update", true)
        .equals("members", json!([{ "id": user.id, "name": user.name }]))
        .equals("activity", json!([]))
        .equals("workspace.project.id", project.id)
        .missing("counts")
        .missing("chart")
        .deferred("chart", &["chart"]);
    page.load_deferred_props()
        .await
        .has_count("chart.hours", 24)
        .has_count("chart.days", 14);

    app.get(format!("{url}?event={older}"))
        .acting_as(&user)
        .await
        .assert_inertia()
        .equals("detail.event.event_id", older.clone())
        .equals("detail.navigation.newer", latest.clone())
        .equals("detail.laravel.kind", "queue_job")
        .equals(
            "detail.exceptions.0.frames.0.function",
            "App\\Services\\InvoiceMailer::send",
        )
        .missing("detail.frames");

    app.get(format!("{url}?event={}", older.to_uppercase()))
        .acting_as(&user)
        .await
        .assert_ok();
    app.get(format!("{url}?event=not-a-uuid"))
        .acting_as(&user)
        .await
        .assert_not_found();

    Ok(())
}

/// The client comes from the header at the read, so an event from before the tags has it too.
#[laravel::test]
async fn the_event_has_the_browser_the_system_and_the_device(app: Application) -> laravel::Result<()> {
    let (user, _, project) = workspace(Role::Member).await?;
    let issue = create_issue(project.id, NewIssue::default()).await?;
    let nothing = json!({ "browser": null, "os": null, "device": null });
    let pixel = "Mozilla/5.0 (Linux; Android 15; Pixel 9) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/143.0.0.0 Mobile Safari/537.36";
    let cases = [
        (
            json!({ "headers": { "user-agent": pixel } }),
            json!({ "browser": "Chrome 143", "os": "Android 15", "device": "Pixel 9" }),
        ),
        (
            json!({ "headers": { "User-Agent": "curl/8.5.0" } }),
            json!({ "browser": "curl 8", "os": null, "device": null }),
        ),
        (json!({ "headers": { "User-Agent": "[Filtered]" } }), nothing.clone()),
        (json!({ "headers": { "User-Agent": 7 } }), nothing.clone()),
        (json!({ "headers": [] }), nothing.clone()),
        (json!(null), nothing),
    ];

    for (request, client) in cases {
        let mut event = fixture("message-only");
        event["request"] = request;
        let (_, id) = create_event(issue, event).await?;
        app.get(format!("{}?event={id}", page_url(project.id, issue)))
            .acting_as(&user)
            .await
            .assert_inertia()
            .equals("detail.event.client", client);
    }

    Ok(())
}

/// The retention deletes old events, and an old alert still links to its event.
#[laravel::test]
async fn a_link_to_a_deleted_event_opens_the_newest_event_with_a_notice(app: Application) -> laravel::Result<()> {
    let (user, _, project) = workspace(Role::Member).await?;
    let issue = create_issue(project.id, NewIssue::default()).await?;
    let url = page_url(project.id, issue);
    let deleted = format!("{url}?event=00000000-0000-4000-8000-000000000000");

    app.get(&deleted)
        .acting_as(&user)
        .follow_redirects()
        .await
        .assert_inertia()
        .component("issues/Show")
        .flash("toast.message", "The event of this link is deleted.");

    create_event(issue, fixture("message-only")).await?;
    let notice = "The event of this link is deleted. This is the newest event.";
    app.get(&deleted)
        .acting_as(&user)
        .follow_redirects()
        .await
        .assert_inertia()
        .component("issues/Show")
        .flash("toast.message", notice);

    app.get(&deleted).acting_as(&user).await.assert_redirect_to(&url);

    // An event of a project that the user cannot read gets the same answer.
    let (_, _, other_project) = workspace(Role::Member).await?;
    let other_issue = create_issue(other_project.id, NewIssue::default()).await?;
    let (_, hidden) = create_event(other_issue, fixture("message-only")).await?;
    app.get(format!("{url}?event={hidden}"))
        .acting_as(&user)
        .follow_redirects()
        .await
        .assert_inertia()
        .component("issues/Show")
        .flash("toast.message", notice);

    // An event of another issue of the project exists, so its link is wrong.
    let second = create_issue(project.id, NewIssue::default()).await?;
    let (_, of_second) = create_event(second, fixture("message-only")).await?;
    app.get(format!("{url}?event={of_second}"))
        .acting_as(&user)
        .await
        .assert_not_found();

    // The poll of an open page does not change the event of the page.
    app.get(&deleted)
        .acting_as(&user)
        .header("X-Inertia", "true")
        .header("X-Inertia-Partial-Component", "issues/Show")
        .header("X-Inertia-Partial-Data", "counts")
        .await
        .assert_not_found();

    Ok(())
}

#[laravel::test]
async fn the_latest_event_is_the_one_received_last(app: Application) -> laravel::Result<()> {
    let (user, _, project) = workspace(Role::Member).await?;
    let issue = create_issue(project.id, NewIssue::default()).await?;
    let (_, received_last) = create_event(issue, fixture("message-only")).await?;
    // The worker wrote this event later, but the ingest received it earlier.
    let (late_row, written_last) = create_event(issue, fixture("laravel-queue-job")).await?;
    let earlier = utc::civil(laravel::now().timestamp().checked_sub(1.hour())?);
    db::table("events")
        .filter(col("id").eq(late_row))
        .update(db::values! { received_at: earlier })
        .await?;

    app.get(page_url(project.id, issue))
        .acting_as(&user)
        .await
        .assert_ok()
        .assert_inertia()
        .equals("detail.event.event_id", received_last.clone())
        .equals("detail.navigation.latest", received_last.clone());
    assert_ne!(received_last, written_last);

    Ok(())
}

#[laravel::test]
async fn the_laravel_queue_job_event(app: Application) -> laravel::Result<()> {
    let (user, _, project) = workspace(Role::Owner).await?;
    let issue = create_issue(project.id, NewIssue::default()).await?;
    create_event(issue, fixture("laravel-queue-job")).await?;

    let page = app
        .get(page_url(project.id, issue))
        .acting_as(&user)
        .await
        .assert_inertia();

    page.equals("detail.event.transaction", "App\\Jobs\\SendInvoiceEmail")
        .has_count("detail.exceptions", 1)
        .equals("detail.exceptions.0.type", "RuntimeException")
        .equals("detail.exceptions.0.frames.0.in_app", true)
        .equals("detail.exceptions.0.frames.0.lineno", 27)
        .has_count("detail.exceptions.0.frames.0.pre_context", 3)
        .equals("detail.exceptions.0.frames.3.in_app", false)
        .equals("detail.breadcrumbs.0.category", "queue.job")
        .equals("detail.user", json!({ "id": "42", "email": "ana@example.com" }))
        .equals("detail.request", json!(null))
        .equals("detail.contexts.os.name", "Linux")
        .equals("detail.laravel.kind", "queue_job")
        .equals(
            "detail.laravel.queue_job",
            json!({
                "job": "App\\Jobs\\SendInvoiceEmail",
                "queue": "emails",
                "connection": "redis",
                "attempts": 3,
                "message_id": "5d1c7b8e-2f4a-4e6b-9c3d-8a7f6e5d4c3b",
            }),
        )
        .equals("detail.laravel.versions.laravel", "v13.17.0")
        .equals("detail.laravel.versions.php", "8.4.28");

    Ok(())
}

#[laravel::test]
async fn the_laravel_panel_reads_the_contexts_of_the_mothtrap_sdk(app: Application) -> laravel::Result<()> {
    let (user, _, project) = workspace(Role::Owner).await?;
    let request_issue = create_issue(project.id, NewIssue::default()).await?;
    create_event(request_issue, fixture("rustybar-laravel-request")).await?;

    // A failed job of mothtrap-laravel: the job context, and the command context of the worker.
    let mut job_event = fixture("rustybar-laravel-request");
    let payload = job_event.as_object_mut().unwrap();
    payload.remove("request");
    payload.insert("transaction".into(), json!("App\\Jobs\\SendInvoiceEmail"));
    payload["contexts"]["framework"] = json!({ "name": "laravel", "version": "13.17.0" });
    payload["contexts"]["command"] = json!({ "name": "queue:work" });
    payload["contexts"]["job"] = json!({
        "name": "App\\Jobs\\SendInvoiceEmail",
        "id": "7f3e9c1a-0b2d-4e5f-8a6b-1c2d3e4f5a6b",
        "queue": "emails",
        "connection": "redis",
        "attempts": 3,
        "max_tries": 3,
    });
    let job_issue = create_issue(project.id, NewIssue::default()).await?;
    create_event(job_issue, job_event).await?;

    app.get(page_url(project.id, request_issue))
        .acting_as(&user)
        .await
        .assert_inertia()
        .equals(
            "detail.event.source",
            json!({ "protocol": "rustybar", "endpoint": "batch" }),
        )
        .equals("detail.laravel.kind", "route")
        .equals(
            "detail.laravel.route",
            json!({
                "method": "POST",
                "uri": "/checkout/{order}",
                "name": "checkout.store",
                "action": "App\\Http\\Controllers\\CheckoutController@store",
                "url": "https://shop.example.com/checkout/77",
            }),
        )
        .equals(
            "detail.laravel.versions",
            json!({ "laravel": "13.2.0", "php": "8.4.2", "sdk": "rustybar.php.laravel 0.1.0" }),
        );

    app.get(page_url(project.id, job_issue))
        .acting_as(&user)
        .await
        .assert_inertia()
        .equals("detail.laravel.kind", "queue_job")
        .equals(
            "detail.laravel.queue_job",
            json!({
                "job": "App\\Jobs\\SendInvoiceEmail",
                "queue": "emails",
                "connection": "redis",
                "attempts": 3,
                "max_tries": 3,
                "message_id": "7f3e9c1a-0b2d-4e5f-8a6b-1c2d3e4f5a6b",
            }),
        )
        .equals("detail.laravel.command", json!({ "name": "queue:work" }))
        .equals("detail.laravel.route", json!(null))
        .equals("detail.laravel.versions.laravel", "13.17.0")
        .equals("detail.laravel.versions.php", "8.4.2");

    Ok(())
}

#[laravel::test]
async fn the_other_fixtures(app: Application) -> laravel::Result<()> {
    let (user, _, project) = workspace(Role::Owner).await?;
    let detail = |fixture_name: &'static str| {
        let app = &app;
        let user = user.clone();
        let project_id = project.id;
        async move {
            let issue = create_issue(project_id, NewIssue::default()).await.unwrap();
            create_event(issue, fixture(fixture_name)).await.unwrap();
            let page = app
                .get(page_url(project_id, issue))
                .acting_as(&user)
                .await
                .assert_inertia();
            page.prop("detail").cloned().unwrap()
        }
    };

    let http = detail("pii-scrubbed").await;
    assert_eq!(http["laravel"]["kind"], "route");
    assert_eq!(
        http["laravel"]["route"],
        json!({ "method": "POST", "uri": "POST /checkout/pay", "url": "https://shop.example.com/checkout/pay" })
    );
    assert_eq!(
        http["request"]["query"],
        json!([["token", "[Filtered]"], ["page", "2"]])
    );
    assert_eq!(http["request"]["headers"]["Authorization"], "[Filtered]");
    assert_eq!(http["request"]["data"]["password"], "[Filtered]");

    let command = detail("rollbar-message").await;
    assert_eq!(command["laravel"]["kind"], "command");
    assert_eq!(
        command["laravel"]["command"],
        json!({ "name": "export:nightly", "input": "export:nightly" })
    );
    assert_eq!(command["exceptions"], json!([]));
    assert!(command["event"]["message"].is_string());

    let chained = detail("python-chained-exception").await;
    let types: Vec<&Value> = chained["exceptions"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| &e["type"])
        .collect();
    assert_eq!(types, [&json!("RefundError"), &json!("KeyError")]);
    assert_eq!(chained["laravel"], json!(null));
    assert_eq!(chained["request"]["method"], "POST");

    for name in [
        "js-browser-breadcrumbs",
        "node-unhandled-rejection",
        "rollbar-js-trace-telemetry",
        "rollbar-trace-chain",
    ] {
        let detail = detail(name).await;
        assert!(detail["event"].is_object(), "{name}");
    }

    Ok(())
}

#[laravel::test]
async fn the_stack_trace_of_a_message_is_one_entry_with_no_type(app: Application) -> laravel::Result<()> {
    let (user, _, project) = workspace(Role::Owner).await?;
    let issue = create_issue(project.id, NewIssue::default()).await?;
    let mut payload = fixture("message-only");
    payload["stacktrace"] = json!({ "frames": [
        { "function": "main", "filename": "billing/run.py", "lineno": 3, "in_app": true },
        { "function": "charge", "filename": "billing/charge.py", "lineno": 41, "in_app": true },
    ]});
    create_event(issue, payload).await?;

    app.get(page_url(project.id, issue))
        .acting_as(&user)
        .await
        .assert_inertia()
        .has_count("detail.exceptions", 1)
        .equals("detail.exceptions.0.type", json!(null))
        .equals("detail.exceptions.0.value", "Retrying charge 3 of 5 for order 1042")
        .equals("detail.exceptions.0.frames.0.function", "charge")
        .equals("detail.exceptions.0.frames.1.function", "main");

    Ok(())
}

#[laravel::test]
async fn a_symbolicated_event_gives_the_minified_frames_in_raw_frames(app: Application) -> laravel::Result<()> {
    let (user, _, project) = workspace(Role::Member).await?;
    let issue = create_issue(project.id, NewIssue::default()).await?;
    let url = "https://shop.example.com/build/assets/app-3f9c2a1b.js";
    let mut payload = fixture("message-only");
    payload["platform"] = json!("javascript");
    payload["exception"] = json!({ "values": [{
        "type": "Error",
        "value": "Card declined for order 7",
        "stacktrace": { "frames": [
            { "function": "submitOrders", "filename": "src/app.js", "abs_path": url, "lineno": 4, "colno": 18, "in_app": true },
            { "function": "chargeCard", "filename": "src/checkout.js", "abs_path": url, "lineno": 3, "colno": 19, "in_app": true,
              "context_line": "        throw new Error(`Card declined`);" },
        ] },
        "raw_stacktrace": { "frames": [
            { "function": "n", "filename": url, "abs_path": url, "lineno": 1, "colno": 161, "in_app": true },
            { "function": "e", "filename": url, "abs_path": url, "lineno": 1, "colno": 48, "in_app": true },
        ] },
    }] });
    let (_, symbolicated) = create_event(issue, payload).await?;

    app.get(page_url(project.id, issue))
        .acting_as(&user)
        .await
        .assert_inertia()
        .equals("detail.event.event_id", symbolicated)
        .equals("detail.exceptions.0.frames.0.function", "chargeCard")
        .equals("detail.exceptions.0.frames.0.filename", "src/checkout.js")
        .has_count("detail.exceptions.0.raw_frames", 2)
        .equals("detail.exceptions.0.raw_frames.0.function", "e")
        .equals("detail.exceptions.0.raw_frames.0.colno", 48)
        .equals("detail.exceptions.0.raw_frames.0.filename", url)
        .equals("detail.exceptions.0.raw_frames.0.source_url", json!(null))
        .equals("detail.exceptions.0.raw_frames.1.function", "n");

    let token = app::services::api_tokens::create_token(&user, "agent", &["issues:read".to_owned()], None)
        .await?
        .expect("a valid token")
        .plain_text;
    app.get(format!("/api/v1/issues/{issue}"))
        .token(&token)
        .await
        .assert_ok()
        .assert_json_path("data.exceptions.0.raw_frames.0.colno", 48)
        .assert_json_path("data.exceptions.0.frames.0.lineno", 3);

    Ok(())
}

/// The file of an inline script is the URL of a page, so the page and the API say what the frame is.
#[laravel::test]
async fn a_frame_of_an_inline_script_says_so(app: Application) -> laravel::Result<()> {
    let (user, _, project) = workspace(Role::Member).await?;
    let issue = create_issue(project.id, NewIssue::default()).await?;
    let mut payload = fixture("message-only");
    payload["platform"] = json!("javascript");
    payload["request"] = json!({ "url": "https://shop.example.com/cart/12" });
    let frame = |file: &str, module: &str| json!({ "abs_path": file, "filename": file, "module": module, "lineno": 4, "in_app": true });
    // The ingest does not trust a frame with two different places.
    let mut two_places = frame("https://shop.example.com/js/cart.js", "orders/981");
    two_places["abs_path"] = json!("https://shop.example.com/orders/981");
    payload["exception"] = json!({ "values": [{
        "type": "TypeError",
        "value": "cart is undefined",
        "stacktrace": { "frames": [
            frame("https://shop.example.com/js/cart.js", "js/cart.js"),
            two_places,
            frame("https://shop.example.com/orders/981", "orders/981"),
        ] },
    }] });
    create_event(issue, payload).await?;

    app.get(page_url(project.id, issue))
        .acting_as(&user)
        .await
        .assert_inertia()
        .equals("detail.exceptions.0.frames.0.inline_script", true)
        .missing("detail.exceptions.0.frames.1.inline_script")
        .missing("detail.exceptions.0.frames.2.inline_script");

    Ok(())
}

/// The page and the API say which frames stay minified because of the limit of one event.
#[laravel::test]
async fn a_frame_with_a_skipped_source_map_says_so(app: Application) -> laravel::Result<()> {
    let (user, _, project) = workspace(Role::Member).await?;
    let issue = create_issue(project.id, NewIssue::default()).await?;
    let mut payload = fixture("message-only");
    payload["exception"] = json!({ "values": [{
        "type": "Error",
        "value": "Card declined for order 7",
        "stacktrace": { "frames": [
            { "function": "submitOrders", "filename": "src/app.js", "lineno": 4, "in_app": true },
            { "function": "e", "filename": "/build/old.js", "lineno": 1, "in_app": true, "source_map_skipped": true },
        ] },
    }] });
    create_event(issue, payload).await?;

    app.get(page_url(project.id, issue))
        .acting_as(&user)
        .await
        .assert_inertia()
        .equals("detail.exceptions.0.frames.0.source_map_skipped", true)
        .missing("detail.exceptions.0.frames.1.source_map_skipped");

    Ok(())
}

#[laravel::test]
async fn an_event_with_no_source_map_has_null_raw_frames(app: Application) -> laravel::Result<()> {
    let (user, _, project) = workspace(Role::Member).await?;
    let issue = create_issue(project.id, NewIssue::default()).await?;
    create_event(issue, fixture("laravel-queue-job")).await?;

    app.get(page_url(project.id, issue))
        .acting_as(&user)
        .await
        .assert_inertia()
        .equals("detail.exceptions.0.raw_frames", json!(null));

    Ok(())
}

#[laravel::test]
async fn the_issue_times_are_utc_with_a_z_and_an_issue_can_have_no_event(app: Application) -> laravel::Result<()> {
    let (user, _, project) = workspace(Role::Owner).await?;
    let issue = create_issue(
        project.id,
        NewIssue {
            first_seen: Some(at("2026-12-11 08:00:00")),
            last_seen: Some(at("2026-12-11 09:00:00")),
            times_seen: 12,
            users_seen: 4,
            ..NewIssue::default()
        },
    )
    .await?;

    app.get(page_url(project.id, issue))
        .acting_as(&user)
        .await
        .assert_inertia()
        .equals("detail.issue.first_seen", "2026-12-11T08:00:00Z")
        .equals("detail.issue.last_seen", "2026-12-11T09:00:00Z")
        .equals("detail.issue.resolved_at", json!(null))
        .equals("detail.issue.times_seen", 12)
        .equals("detail.issue.times_sampled", 0)
        .equals("detail.issue.users_seen", 4)
        .equals("detail.issue.assignee", json!(null))
        .equals("detail.event", json!(null))
        .equals("detail.navigation", json!(null))
        .equals("detail.exceptions", json!([]));

    Ok(())
}

#[laravel::test]
async fn a_poll_reloads_only_the_counts(app: Application) -> laravel::Result<()> {
    let (user, _, project) = workspace(Role::Owner).await?;
    let issue = create_issue(
        project.id,
        NewIssue {
            times_seen: 3,
            users_seen: 1,
            ..NewIssue::default()
        },
    )
    .await?;
    let page = app
        .get(page_url(project.id, issue))
        .acting_as(&user)
        .await
        .assert_inertia();

    db::table("issues")
        .filter(col("id").eq(issue))
        .update(db::values! { times_seen: 7, times_sampled: 4, users_seen: 2, last_seen: at("2026-12-13 10:00:00") })
        .await?;

    page.reload_only(&["counts"])
        .await
        .equals(
            "counts",
            json!({ "times_seen": 7, "times_sampled": 4, "users_seen": 2, "last_seen": "2026-12-13T10:00:00Z" }),
        )
        .missing("detail")
        .missing("members")
        .missing("activity")
        .missing("can");

    Ok(())
}

#[laravel::test]
async fn the_tag_summary_has_the_top_values_and_their_share(app: Application) -> laravel::Result<()> {
    let (user, _, project) = workspace(Role::Owner).await?;
    let issue = create_issue(project.id, NewIssue::default()).await?;

    for (index, (environment, release)) in [
        ("production", "1.0"),
        ("production", "1.1"),
        ("production", "1.1"),
        ("staging", "1.1"),
    ]
    .into_iter()
    .enumerate()
    {
        let (event, _) = create_event_in(issue, fixture("message-only"), Some(environment), Some(release)).await?;
        add_tag(event, "browser", if index == 0 { "Firefox" } else { "Chrome" }).await?;
    }

    app.get(page_url(project.id, issue))
        .acting_as(&user)
        .await
        .assert_inertia()
        .has_count("detail.tags", 3)
        .equals("detail.tags.0.key", "browser")
        .equals("detail.tags.0.total", 4)
        .equals(
            "detail.tags.0.values",
            json!([
                { "value": "Chrome", "count": 3, "share": 0.75 },
                { "value": "Firefox", "count": 1, "share": 0.25 },
            ]),
        )
        .equals("detail.tags.1.key", "environment")
        .equals(
            "detail.tags.1.values",
            json!([
                { "value": "production", "count": 3, "share": 0.75 },
                { "value": "staging", "count": 1, "share": 0.25 },
            ]),
        )
        .equals("detail.tags.2.key", "release")
        .equals("detail.tags.2.values.0.value", "1.1");

    Ok(())
}

/// The names from the user agent and the tags that an app sent are one entry for each value.
#[laravel::test]
async fn the_tag_summary_has_the_browser_the_system_and_the_device(app: Application) -> laravel::Result<()> {
    let (user, _, project) = workspace(Role::Owner).await?;
    let issue = create_issue(project.id, NewIssue::default()).await?;
    for (key, browser) in [
        ("column", "Safari"),
        ("column", "Chrome"),
        ("tag", "Safari"),
        ("tag", "kiosk"),
    ] {
        let (event, _) = create_event_in(issue, fixture("message-only"), None, None).await?;
        if key == "column" {
            add_client(event, "browser", browser).await?;
            add_client(event, "os", "iOS").await?;
        } else {
            add_tag(event, "browser", browser).await?;
        }
    }

    app.get(page_url(project.id, issue))
        .acting_as(&user)
        .await
        .assert_inertia()
        .equals(
            "detail.tags",
            json!([
                { "key": "browser", "total": 4, "values": [
                    { "value": "Safari", "count": 2, "share": 0.5 },
                    { "value": "Chrome", "count": 1, "share": 0.25 },
                    { "value": "kiosk", "count": 1, "share": 0.25 },
                ] },
                { "key": "os", "total": 2, "values": [{ "value": "iOS", "count": 2, "share": 1.0 }] },
            ]),
        );

    Ok(())
}

#[laravel::test]
async fn the_assignee_and_a_broken_payload(app: Application) -> laravel::Result<()> {
    let (user, _, project) = workspace(Role::Owner).await?;
    let issue = create_issue(
        project.id,
        NewIssue {
            assigned_user_id: Some(user.id),
            ..NewIssue::default()
        },
    )
    .await?;
    let (event, event_id) = create_event(issue, fixture("laravel-queue-job")).await?;
    db::table("events")
        .filter(col("id").eq(event))
        .update(db::values! { payload: b"not gzip".to_vec() })
        .await?;

    app.get(page_url(project.id, issue))
        .acting_as(&user)
        .await
        .assert_ok()
        .assert_inertia()
        .equals("detail.issue.assignee", json!({ "id": user.id, "name": user.name }))
        .equals("detail.event.event_id", event_id)
        .equals("detail.exceptions", json!([]))
        .equals("detail.laravel", json!(null));

    Ok(())
}

#[laravel::test]
async fn the_chart_reads_the_hourly_counts(app: Application) -> laravel::Result<()> {
    app.travel_to("2026-12-13T10:30:00Z".parse::<Timestamp>()?);
    let (user, _, project) = workspace(Role::Owner).await?;
    let issue = create_issue(project.id, NewIssue::default()).await?;
    add_hourly_count(issue, at("2026-12-13 10:00:00"), 3).await?;
    add_hourly_count(issue, at("2026-12-13 09:00:00"), 2).await?;
    add_hourly_count(issue, at("2026-12-05 09:00:00"), 7).await?;
    add_hourly_count(issue, at("2026-11-01 09:00:00"), 100).await?;

    app.get(page_url(project.id, issue))
        .acting_as(&user)
        .await
        .assert_inertia()
        .load_deferred_props()
        .await
        .equals("chart.hours.23", json!({ "time": "2026-12-13T10:00:00Z", "count": 3 }))
        .equals("chart.hours.22", json!({ "time": "2026-12-13T09:00:00Z", "count": 2 }))
        .equals("chart.hours.0.time", "2026-12-12T11:00:00Z")
        .equals("chart.days.13", json!({ "time": "2026-12-13", "count": 5 }))
        .equals("chart.days.5", json!({ "time": "2026-12-05", "count": 7 }))
        .equals("chart.days.0.time", "2026-11-30");

    // The list rows show the same counts as a 24-hour sparkline.
    app.get(format!("/projects/{}/issues", project.id))
        .acting_as(&user)
        .await
        .assert_inertia()
        .equals("issues.data.0.sparkline.23", 3)
        .equals("issues.data.0.sparkline.22", 2);

    Ok(())
}

#[laravel::test]
async fn the_activity_lists_the_comments_and_the_changes_newest_first(app: Application) -> laravel::Result<()> {
    app.travel_to("2026-12-13T10:00:00Z".parse::<Timestamp>()?);
    let (user, _, project) = workspace(Role::Owner).await?;
    let issue = create_issue(project.id, NewIssue::default()).await?;
    let base = format!("/projects/{}/issues/{issue}", project.id);

    app.post(format!("{base}/status"))
        .acting_as(&user)
        .json(json!({ "status": "resolved" }))
        .await
        .assert_redirect();
    app.travel(1.minute());
    app.post(format!("{base}/comments"))
        .acting_as(&user)
        .json(json!({ "body": "Look at the import job." }))
        .await
        .assert_redirect();

    app.get(&base)
        .acting_as(&user)
        .await
        .assert_inertia()
        .has_count("activity", 2)
        .equals("activity.0.type", "comment")
        .equals("activity.0.body", "Look at the import job.")
        .equals("activity.0.user", user.name.clone())
        .equals("activity.0.created_at", "2026-12-13T10:01:00Z")
        .equals("activity.1.type", "resolved")
        .equals("activity.1.data", json!(null))
        .equals("activity.1.body", json!(null));

    Ok(())
}

/// No page shows a deleted event, so the activity gives no event to link to.
#[laravel::test]
async fn a_rise_of_the_level_names_its_event_until_the_event_is_deleted(app: Application) -> laravel::Result<()> {
    let (user, _, project) = workspace(Role::Member).await?;
    let issue = create_issue(project.id, NewIssue::default()).await?;
    let (_, stored) = create_event(issue, fixture("message-only")).await?;
    for event_id in [stored.as_str(), "00000000-0000-4000-8000-000000000000"] {
        create!(IssueActivity {
            issue_id: issue,
            user_id: None::<UserId>,
            activity_type: "level_raised",
            data: Some(json!({ "from": "warning", "to": "fatal", "event_id": event_id })),
        })
        .await?;
    }

    app.get(page_url(project.id, issue))
        .acting_as(&user)
        .await
        .assert_inertia()
        .equals(
            "activity.0.data",
            json!({ "from": "warning", "to": "fatal", "event_id": null }),
        )
        .equals("activity.1.data.event_id", stored);

    Ok(())
}

#[laravel::test]
async fn an_issue_of_another_project_or_organization_answers_404(app: Application) -> laravel::Result<()> {
    let (user, organization, project) = workspace(Role::Owner).await?;
    let other = app::actions::create_project::create_project(&organization, "Other", None).await?;
    let foreign = create_issue(other.id, NewIssue::default()).await?;
    let own = create_issue(project.id, NewIssue::default()).await?;
    let (stranger, _, _) = workspace(Role::Owner).await?;

    app.get(page_url(project.id, foreign))
        .acting_as(&user)
        .await
        .assert_not_found();
    app.get(page_url(project.id, own))
        .acting_as(&stranger)
        .await
        .assert_not_found();
    app.get(format!("/projects/{}/issues/abc", project.id))
        .acting_as(&user)
        .await
        .assert_not_found();

    Ok(())
}

#[laravel::test]
async fn a_large_payload_keeps_the_issue_page_fast(app: Application) -> laravel::Result<()> {
    let (user, _, project) = workspace(Role::Owner).await?;
    let issue = create_issue(project.id, NewIssue::default()).await?;
    let mut payload = fixture("laravel-queue-job");
    let mut frame = payload["exception"]["values"][0]["stacktrace"]["frames"][3].clone();
    frame["vars"] = json!({ "payload": "x".repeat(3200) });
    payload["exception"]["values"][0]["stacktrace"]["frames"] = Value::Array(vec![frame; 250]);
    let crumb = payload["breadcrumbs"][0].clone();
    payload["breadcrumbs"] = Value::Array(vec![crumb; 100]);
    let (_, large) = create_event(issue, payload).await?;

    for _ in 0..50 {
        create_event(issue, fixture("message-only")).await?;
    }

    let start = std::time::Instant::now();
    app.get(format!("{}?event={large}", page_url(project.id, issue)))
        .acting_as(&user)
        .await
        .assert_ok()
        .assert_inertia()
        .has_count("detail.exceptions.0.frames", 250)
        .has_count("detail.breadcrumbs", 100);

    // PHP allowed 1.5 s on a release build. A debug build on a shared machine is slower, so the
    // bound only catches a page that reads every event of the issue.
    assert!(
        start.elapsed().as_secs() < 10,
        "The issue page took {:?}.",
        start.elapsed()
    );

    Ok(())
}

#[laravel::test]
async fn the_page_shows_the_short_id(app: Application) -> laravel::Result<()> {
    let (user, _, project) = workspace(Role::Member).await?;
    let issue = create_issue(project.id, NewIssue::default()).await?;

    app.get(page_url(project.id, issue))
        .acting_as(&user)
        .await
        .assert_inertia()
        .equals("detail.issue.id", issue)
        .equals("detail.issue.short_id", format!("MOTH-{issue}"));

    Ok(())
}

fn shop_prefix_app() -> Application {
    app::testing::configure()
        .with_env("MOTHTRAP_ISSUE_PREFIX", "SHOP")
        .create()
}

#[laravel::test(app = shop_prefix_app)]
async fn the_issue_prefix_sets_the_short_id(app: Application) -> laravel::Result<()> {
    let (user, _, project) = workspace(Role::Member).await?;
    let issue = create_issue(project.id, NewIssue::default()).await?;

    app.get(page_url(project.id, issue))
        .acting_as(&user)
        .await
        .assert_inertia()
        .equals("detail.issue.short_id", format!("SHOP-{issue}"));
    app.get(format!("/projects/{}/issues?query=SHOP-{issue}", project.id))
        .acting_as(&user)
        .await
        .assert_redirect_to(page_url(project.id, issue));
    app.get(format!("/projects/{}/issues?query=MOTH-{issue}", project.id))
        .acting_as(&user)
        .await
        .assert_inertia()
        .has_count("issues.data", 0);

    Ok(())
}

#[test]
fn an_issue_prefix_that_is_not_valid_stops_the_start() {
    match app::testing::configure()
        .with_env("MOTHTRAP_ISSUE_PREFIX", "shop-1")
        .try_create()
    {
        Ok(_) => panic!("the app started with MOTHTRAP_ISSUE_PREFIX=shop-1"),
        Err(error) => {
            let error = error.to_string();
            assert!(error.contains("MOTHTRAP_ISSUE_PREFIX"), "{error}");
            assert!(error.contains("shop-1"), "{error}");
        }
    }
}
