//! The REST API under `/api/v1`. Ported from `ApiTest`, `PageShapeTest` and `NotFoundBodyTest`
//! (php-final), with the token rules of the Sanctum guard.

mod support;

use app::actions::project_keys;
use app::models::{
    IssueComment, KeyKind, KeyScope, Organization, PersonalAccessToken, Project, ProjectKey, Role, User, UserId,
};
use app::services::api_tokens;
use laravel::db::{self, col, values};
use laravel::model::{create, update};
use laravel::testing::prelude::*;
use serde_json::Value;
use support::*;

async fn token(user: &User, abilities: &[&str]) -> String {
    let abilities: Vec<String> = abilities.iter().map(|ability| (*ability).to_owned()).collect();

    api_tokens::create_token(user, "agent", &abilities, None)
        .await
        .expect("the database answers")
        .expect("the token request is valid")
        .plain_text
}

fn token_id(token: &str) -> i64 {
    token.split('|').next().unwrap_or_default().parse().unwrap_or_default()
}

fn titles(body: &Value) -> Vec<String> {
    body["data"]
        .as_array()
        .expect("a data list")
        .iter()
        .map(|item| item["title"].as_str().unwrap_or_default().to_owned())
        .collect()
}

#[laravel::test]
async fn a_request_with_no_token_gets_401(app: Application) -> laravel::Result<()> {
    app.get("/api/v1/projects")
        .await
        .assert_status(401)
        .assert_exact_json(json!({ "message": "Unauthenticated." }));

    // A browser request also gets JSON, not a redirect to the login page.
    app.get("/api/v1/projects")
        .header("accept", "text/html")
        .await
        .assert_status(401);

    Ok(())
}

#[laravel::test]
async fn a_session_alone_gets_401(app: Application) -> laravel::Result<()> {
    let (user, _, _) = workspace(Role::Owner).await?;

    app.get("/api/v1/projects").acting_as(&user).await.assert_status(401);

    Ok(())
}

#[laravel::test]
async fn a_real_bearer_token_works_and_checks_its_ability(app: Application) -> laravel::Result<()> {
    let (user, _, project) = workspace(Role::Owner).await?;
    let token = token(&user, &["projects:read"]).await;

    app.get("/api/v1/projects")
        .token(&token)
        .await
        .assert_ok()
        .assert_json_path("data.0.id", project.id);
    app.get(format!("/api/v1/projects/{}/issues", project.id))
        .token(&token)
        .await
        .assert_status(403)
        .assert_exact_json(json!({ "message": "This token does not have the issues:read ability." }));

    let used = PersonalAccessToken::query().first().await?.expect("the token row");
    assert!(used.last_used_at.is_some(), "the guard writes last_used_at");

    Ok(())
}

#[laravel::test]
async fn a_token_from_the_php_app_keeps_working(app: Application) -> laravel::Result<()> {
    let (user, _, project) = workspace(Role::Owner).await?;

    // Sanctum stored the SHA-256 of the part after `|`, and NULL, `[]` or `["*"]` for full access.
    for (name, abilities) in [("null", None), ("empty", Some("[]")), ("star", Some("[\"*\"]"))] {
        let secret = format!("{name}-secret-from-php");
        let row = create!(PersonalAccessToken {
            tokenable_type: "App\\Models\\User",
            tokenable_id: user.id.get(),
            name: name,
            token: api_tokens::hash(&secret),
            abilities: abilities.map(str::to_owned),
        })
        .await?;

        app.get(format!("/api/v1/projects/{}/issues", project.id))
            .token(format!("{}|{secret}", row.id))
            .await
            .assert_ok();
    }

    Ok(())
}

#[laravel::test]
async fn the_guard_refuses_bad_tokens(app: Application) -> laravel::Result<()> {
    let (user, _, _) = workspace(Role::Owner).await?;
    let valid = token(&user, &["projects:read"]).await;
    let (id, secret) = valid.split_once('|').expect("id|secret");

    for bad in [
        secret.to_owned(),
        format!("{id}|wrong"),
        format!("x{id}|{secret}"),
        format!("{id}|{secret}{}", "a".repeat(600)),
        format!("999{id}|{secret}"),
    ] {
        app.get("/api/v1/projects").token(&bad).await.assert_status(401);
    }

    // The token only works in the Authorization header.
    app.get(format!("/api/v1/projects?token={valid}"))
        .await
        .assert_status(401);

    let expired = token(&user, &["projects:read"]).await;
    let past = app::support::utc::civil(laravel::now().timestamp().checked_sub(1.minute())?);
    db::table("personal_access_tokens")
        .filter(col("id").eq(token_id(&expired)))
        .update(values! { expires_at: past })
        .await?;
    app.get("/api/v1/projects").token(&expired).await.assert_status(401);

    let broken = token(&user, &["projects:read"]).await;
    db::table("personal_access_tokens")
        .filter(col("id").eq(token_id(&broken)))
        .update(values! { abilities: "not json" })
        .await?;
    app.get("/api/v1/projects").token(&broken).await.assert_status(401);

    db::table("personal_access_tokens")
        .filter(col("id").eq(token_id(&valid)))
        .update(values! { tokenable_id: 999_999 })
        .await?;
    app.get("/api/v1/projects").token(&valid).await.assert_status(401);

    Ok(())
}

#[laravel::test]
async fn the_projects(app: Application) -> laravel::Result<()> {
    let (user, _, project) = workspace(Role::Owner).await?;
    // The Sentry key and the Rollbar token of v0.8.0 and older stay in the table, but the API
    // does not show them.
    key(&project, "Default", KeyKind::Sentry, None).await?;
    key(
        &project,
        "Server token",
        KeyKind::Rollbar,
        Some(KeyScope::PostServerItem),
    )
    .await?;
    let other = create!(Organization {
        name: "Other",
        slug: "other"
    })
    .await?;
    let hidden = create!(Project::factory() { organization_id: other.id }).await?;
    let token = token(&user, &["projects:read"]).await;

    app.get("/api/v1/projects")
        .token(&token)
        .await
        .assert_ok()
        .assert_json_count_at("data", 1)
        .assert_json_path("data.0.name", "Backend")
        .assert_json_path("meta.total", Value::Null);

    let body = app
        .get(format!("/api/v1/projects/{}", project.id))
        .token(&token)
        .await
        .assert_ok()
        .assert_json_missing_path("data.connection.dsn")
        .assert_json_missing_path("data.connection.rollbar")
        .json();

    // The database holds only the digest of the server key, so a show has its hint only.
    let mothtrap = &body["data"]["connection"]["mothtrap"];
    assert_eq!(mothtrap["url"], json!("http://localhost"));
    assert_eq!(mothtrap["server_key"], Value::Null);
    assert!(is_server_key_hint(&mothtrap["server_key_hint"]), "{mothtrap}");
    assert!(mothtrap.get("server_key_masked").is_none());
    assert!(
        mothtrap["browser_key"]
            .as_str()
            .is_some_and(|key| key.len() == 36 && key.starts_with("mtp_")),
        "the browser key is public: {mothtrap}"
    );
    // A browser key with no list accepts each origin.
    assert_eq!(mothtrap["browser_key_allowed_origins"], json!([]), "{mothtrap}");

    let mut browser = ProjectKey::query()
        .filter(ProjectKey::project_id.eq(project.id) & ProjectKey::scope.eq(KeyScope::Browser))
        .first()
        .await?
        .expect("the browser key");
    project_keys::update_key(
        &mut browser,
        project_keys::KeyChanges {
            allowed_origins: laravel::validation::Sometimes::Present(Some(vec!["https://shop.example.com".to_owned()])),
            ..Default::default()
        },
    )
    .await?;
    app.get(format!("/api/v1/projects/{}", project.id))
        .token(&token)
        .await
        .assert_ok()
        .assert_json_path(
            "data.connection.mothtrap.browser_key_allowed_origins",
            json!(["https://shop.example.com"]),
        );

    app.get(format!("/api/v1/projects/{}", hidden.id))
        .token(&token)
        .await
        .assert_status(404)
        .assert_exact_json(json!({ "message": "We cannot find this page." }));
    app.get("/api/v1/projects/abc").token(&token).await.assert_status(404);

    Ok(())
}

#[laravel::test]
async fn create_and_update_a_project(app: Application) -> laravel::Result<()> {
    let (user, _, project) = workspace(Role::Admin).await?;
    let token = token(&user, &["projects:write"]).await;

    let created = app
        .post("/api/v1/projects")
        .token(&token)
        .json(json!({ "name": "Mobile", "platform": "react" }))
        .await;
    created
        .assert_created()
        .assert_json_path("data.name", "Mobile")
        .assert_json_path("data.platform", "react")
        .assert_json_path("data.connection.mothtrap.url", "http://localhost")
        .assert_json_path_where("data.connection.mothtrap.server_key", |key: String| {
            is_mothtrap_key(&key, "mts_")
        })
        .assert_json_path_where("data.connection.mothtrap.browser_key", |key: String| {
            is_mothtrap_key(&key, "mtp_")
        })
        .assert_json_missing_path("data.connection.dsn")
        .assert_json_missing_path("data.connection.rollbar");

    // The create answer has the full server key one time. A show has its hint only.
    let created = created.json();
    let server_key = created["data"]["connection"]["mothtrap"]["server_key"]
        .as_str()
        .unwrap()
        .to_owned();
    let shown = app
        .get(format!("/api/v1/projects/{}", created["data"]["id"]))
        .token(&token)
        .await
        .assert_ok()
        .assert_json_path("data.connection.mothtrap.server_key", Value::Null)
        .assert_json_path(
            "data.connection.mothtrap.server_key_hint",
            format!("mts_{}{}", "•".repeat(28), &server_key[32..]),
        )
        .text();
    assert!(!shown.contains(&server_key));
    assert!(!shown.contains(":sha256:"), "the digest never goes out");

    app.post("/api/v1/projects")
        .token(&token)
        .json(json!({ "name": "No platform" }))
        .await
        .assert_created()
        .assert_json_path("data.platform", Value::Null);

    app.post("/api/v1/projects")
        .token(&token)
        .json(json!({ "platform": "cobol" }))
        .await
        .assert_status(422)
        .assert_invalid(&["name", "platform"]);

    app.patch(format!("/api/v1/projects/{}", project.id))
        .token(&token)
        .json(json!({ "event_retention_days": 14 }))
        .await
        .assert_ok()
        .assert_json_path("data.event_retention_days", 14)
        .assert_json_path("data.name", "Backend");
    app.patch(format!("/api/v1/projects/{}", project.id))
        .token(&token)
        .json(json!({ "event_retention_days": 0 }))
        .await
        .assert_status(422);
    app.patch(format!("/api/v1/projects/{}", project.id))
        .token(&token)
        .json(json!({ "rate_limit_per_minute": null }))
        .await
        .assert_ok()
        .assert_json_path("data.rate_limit_per_minute", Value::Null)
        .assert_json_path("data.hide_emails", false);
    app.patch(format!("/api/v1/projects/{}", project.id))
        .token(&token)
        .json(json!({ "hide_emails": true }))
        .await
        .assert_ok()
        .assert_json_path("data.hide_emails", true)
        .assert_json_path("data.event_retention_days", 14);
    app.patch(format!("/api/v1/projects/{}", project.id))
        .token(&token)
        .json(json!({ "hide_emails": null }))
        .await
        .assert_status(422);

    Ok(())
}

#[laravel::test]
async fn a_member_cannot_create_or_change_projects(app: Application) -> laravel::Result<()> {
    let (user, _, project) = workspace(Role::Member).await?;
    let token = token(&user, &api_tokens::PRODUCT).await;
    let refused = json!({ "message": "This action is unauthorized." });

    app.post("/api/v1/projects")
        .token(&token)
        .json(json!({ "name": "X" }))
        .await
        .assert_status(403)
        .assert_exact_json(refused.clone());
    app.patch(format!("/api/v1/projects/{}", project.id))
        .token(&token)
        .json(json!({ "name": "Y" }))
        .await
        .assert_status(403)
        .assert_exact_json(refused);

    Ok(())
}

#[laravel::test]
async fn list_issues_with_filters_and_cursor_pages(app: Application) -> laravel::Result<()> {
    let (user, _, project) = workspace(Role::Owner).await?;

    for (title, seen) in [
        ("A", "2026-12-14 10:03:00"),
        ("B", "2026-12-14 10:02:00"),
        ("C", "2026-12-14 10:01:00"),
    ] {
        create_issue(
            project.id,
            NewIssue {
                last_seen: Some(at(seen)),
                ..NewIssue::titled(title)
            },
        )
        .await?;
    }
    create_issue(
        project.id,
        NewIssue {
            status: "resolved",
            ..NewIssue::titled("Done")
        },
    )
    .await?;
    let token = token(&user, &["issues:read"]).await;
    let url = format!("/api/v1/projects/{}/issues", project.id);

    let first = app
        .get(format!("{url}?per_page=2"))
        .token(&token)
        .await
        .assert_ok()
        .json();
    assert_eq!(titles(&first), ["A", "B"]);
    assert_eq!(first["meta"]["prev_cursor"], Value::Null);
    let cursor = first["meta"]["next_cursor"].as_str().expect("a next cursor").to_owned();

    let second = app
        .get(format!("{url}?per_page=2&cursor={cursor}"))
        .token(&token)
        .await
        .assert_ok()
        .json();
    assert_eq!(titles(&second), ["C"]);
    assert_eq!(second["meta"]["next_cursor"], Value::Null);
    assert!(second["meta"].get("current_page").is_none());
    let previous = second["meta"]["prev_cursor"]
        .as_str()
        .expect("a previous cursor")
        .to_owned();

    let back = app
        .get(format!("{url}?per_page=2&cursor={previous}"))
        .token(&token)
        .await
        .assert_ok()
        .json();
    assert_eq!(titles(&back), ["A", "B"]);
    assert_eq!(back["meta"]["prev_cursor"], Value::Null);

    let done = app
        .get(format!("{url}?status=resolved"))
        .token(&token)
        .await
        .assert_json_path("data.0.title", "Done")
        .json();
    let done_id = done["data"][0]["id"].as_i64().unwrap();
    assert_eq!(done["data"][0]["short_id"], json!(format!("MOTH-{done_id}")));
    app.get(format!("{url}?status=all&query=MOTH-{done_id}"))
        .token(&token)
        .await
        .assert_json_path("data.0.id", done_id)
        .assert_json_count_at("data", 1);
    app.get(format!("{url}?status=closed"))
        .token(&token)
        .await
        .assert_status(422)
        .assert_invalid(&["status"]);

    Ok(())
}

#[laravel::test]
async fn a_changed_cursor_or_a_cursor_of_another_sort_gets_422(app: Application) -> laravel::Result<()> {
    let (user, _, project) = workspace(Role::Owner).await?;

    for title in ["A", "B", "C"] {
        create_issue(project.id, NewIssue::titled(title)).await?;
    }
    let token = token(&user, &["issues:read"]).await;
    let url = format!("/api/v1/projects/{}/issues", project.id);
    let first = app.get(format!("{url}?per_page=1")).token(&token).await.json();
    let cursor = first["meta"]["next_cursor"].as_str().expect("a cursor").to_owned();
    let (encoded, signature) = cursor.split_once('.').expect("encoded.signature");
    let message = "The cursor is not valid. Send the next_cursor or prev_cursor value of the last page, with the same filters and sort.";

    for bad in [
        format!("{encoded}.{}", "0".repeat(signature.len())),
        format!("{encoded}x.{signature}"),
        encoded.to_owned(),
        "abc".to_owned(),
    ] {
        app.get(format!("{url}?cursor={bad}"))
            .token(&token)
            .await
            .assert_status(422)
            .assert_json_path("errors.cursor.0", message);
    }

    // The cursor of the default sort has no `times_seen`, so the events sort refuses it.
    app.get(format!("{url}?sort=events&cursor={cursor}"))
        .token(&token)
        .await
        .assert_status(422)
        .assert_invalid(&["cursor"]);

    Ok(())
}

#[laravel::test]
async fn the_page_size_is_clamped(app: Application) -> laravel::Result<()> {
    let (user, _, project) = workspace(Role::Owner).await?;
    let token = token(&user, &["issues:read"]).await;
    let url = format!("/api/v1/projects/{}/issues", project.id);

    for (value, size) in [("0", 1), ("500", 100), ("abc", 25), ("7", 7)] {
        app.get(format!("{url}?per_page={value}"))
            .token(&token)
            .await
            .assert_ok()
            .assert_json_path("meta.per_page", size);
    }

    Ok(())
}

#[laravel::test]
async fn get_an_issue_with_the_detail(app: Application) -> laravel::Result<()> {
    let (user, _, project) = workspace(Role::Owner).await?;
    let issue = create_issue(project.id, NewIssue::default()).await?;
    let (_, older) = create_event(issue, fixture("laravel-queue-job")).await?;
    create_event(issue, fixture("python-chained-exception")).await?;
    let token = token(&user, &["issues:read"]).await;

    app.get(format!("/api/v1/issues/{issue}"))
        .token(&token)
        .await
        .assert_ok()
        .assert_json_path("data.exceptions.0.type", "RefundError")
        .assert_json_path("data.navigation.older", older.clone())
        .assert_json_path("data.issue.id", issue)
        .assert_json_path("data.issue.short_id", format!("MOTH-{issue}"));
    app.get(format!("/api/v1/issues/{issue}?event={older}"))
        .token(&token)
        .await
        .assert_ok()
        .assert_json_path("data.laravel.queue_job.queue", "emails")
        .assert_json_path(
            "data.exceptions.0.frames.0.function",
            "App\\Services\\InvoiceMailer::send",
        )
        .assert_json_missing_path("data.frames");
    app.get(format!(
        "/api/v1/issues/{issue}?event=00000000-0000-4000-8000-000000000000"
    ))
    .token(&token)
    .await
    .assert_status(404);

    let (_, other, _) = workspace(Role::Owner).await?;
    let foreign_project = app::actions::create_project::create_project(&other, "Theirs", None).await?;
    let foreign = create_issue(foreign_project.id, NewIssue::default()).await?;
    app.get(format!("/api/v1/issues/{foreign}"))
        .token(&token)
        .await
        .assert_status(404)
        .assert_exact_json(json!({ "message": "We cannot find this page." }));

    Ok(())
}

#[laravel::test]
async fn update_the_status_and_the_assignee(app: Application) -> laravel::Result<()> {
    let (user, organization, project) = workspace(Role::Member).await?;
    let colleague = member_of(&organization, Role::Member).await?;
    let issue = create_issue(
        project.id,
        NewIssue {
            last_release: Some("3.1.0".into()),
            ..NewIssue::default()
        },
    )
    .await?;
    let token = token(&user, &["issues:write"]).await;
    let url = format!("/api/v1/issues/{issue}");

    app.patch(&url)
        .token(&token)
        .json(json!({ "status": "resolved", "in_next_release": true }))
        .await
        .assert_ok()
        .assert_json_path("data.status", "resolved")
        .assert_json_path("data.resolved_in_release", "3.1.0");
    app.patch(&url)
        .token(&token)
        .json(json!({ "status": "muted", "muted_until": "2099-01-01T00:00:00Z" }))
        .await
        .assert_ok()
        .assert_json_path("data.muted_until", "2099-01-01T00:00:00Z");
    app.patch(&url)
        .token(&token)
        .json(json!({ "status": "unresolved", "assignee_id": colleague.id }))
        .await
        .assert_ok()
        .assert_json_path("data.status", "unresolved")
        .assert_json_path("data.assignee.id", colleague.id);
    app.patch(&url)
        .token(&token)
        .json(json!({ "assignee_id": null }))
        .await
        .assert_ok()
        .assert_json_path("data.assignee", Value::Null);

    app.patch(&url).token(&token).json(json!({})).await.assert_status(422);
    app.patch(&url)
        .token(&token)
        .json(json!({ "status": "muted", "muted_until": "2001-01-01T00:00:00Z" }))
        .await
        .assert_status(422);
    app.patch(&url)
        .token(&token)
        .json(json!({ "status": "resolved", "in_release": "3.1.0", "in_next_release": false }))
        .await
        .assert_status(422)
        .assert_invalid(&["in_release", "in_next_release"]);

    let stranger = create!(Organization {
        name: "Far",
        slug: "far"
    })
    .await?;
    let outsider = member_of(&stranger, Role::Member).await?;
    app.patch(&url)
        .token(&token)
        .json(json!({ "assignee_id": outsider.id }))
        .await
        .assert_status(422)
        .assert_invalid(&["assignee_id"]);

    assert_eq!(status_of(issue).await?, "unresolved");
    assert_eq!(activity_types(issue).await?.len(), 5);

    Ok(())
}

#[laravel::test]
async fn a_read_token_cannot_write(app: Application) -> laravel::Result<()> {
    let (user, _, project) = workspace(Role::Owner).await?;
    let issue = create_issue(project.id, NewIssue::default()).await?;
    let token = token(&user, &["issues:read"]).await;

    app.patch(format!("/api/v1/issues/{issue}"))
        .token(&token)
        .json(json!({ "status": "resolved" }))
        .await
        .assert_status(403);
    app.post(format!("/api/v1/issues/{issue}/comments"))
        .token(&token)
        .json(json!({ "body": "x" }))
        .await
        .assert_status(403);

    Ok(())
}

#[laravel::test]
async fn comments(app: Application) -> laravel::Result<()> {
    let (user, _, project) = workspace(Role::Member).await?;
    let issue = create_issue(project.id, NewIssue::default()).await?;
    let token = token(&user, &["issues:read", "issues:write"]).await;
    let url = format!("/api/v1/issues/{issue}/comments");

    app.post(&url)
        .token(&token)
        .json(json!({ "body": "Fixed in #42." }))
        .await
        .assert_created()
        .assert_json_path("data.body", "Fixed in #42.")
        .assert_json_path("data.user.id", user.id);
    app.post(&url)
        .token(&token)
        .json(json!({ "body": "" }))
        .await
        .assert_status(422);
    app.get(&url)
        .token(&token)
        .await
        .assert_ok()
        .assert_json_count_at("data", 1);

    // A comment POST is not idempotent: the same body two times makes two comments.
    app.post(&url)
        .token(&token)
        .json(json!({ "body": "Fixed in #42." }))
        .await
        .assert_created();
    app.get(&url)
        .token(&token)
        .await
        .assert_ok()
        .assert_json_count_at("data", 2)
        .assert_json_missing_path("meta");

    // A comment of a deleted user shows no user.
    let mut first = IssueComment::query().first().await?.expect("a comment");
    update!(first {
        user_id: None::<UserId>
    })
    .await?;
    app.get(&url)
        .token(&token)
        .await
        .assert_json_path("data.0.user", Value::Null);

    Ok(())
}

#[laravel::test]
async fn the_events(app: Application) -> laravel::Result<()> {
    let (user, _, project) = workspace(Role::Owner).await?;
    let issue = create_issue(project.id, NewIssue::default()).await?;
    let mut ids = Vec::new();

    for _ in 0..3 {
        ids.push(create_event(issue, fixture("message-only")).await?.1);
    }
    let token = token(&user, &["issues:read"]).await;

    let list = app
        .get(format!("/api/v1/issues/{issue}/events?per_page=2"))
        .token(&token)
        .await
        .assert_ok()
        .assert_json_missing_path("data.0.payload")
        .json();
    let listed: Vec<&str> = list["data"]
        .as_array()
        .expect("a list")
        .iter()
        .filter_map(|event| event["event_id"].as_str())
        .collect();
    assert_eq!(listed, [ids[2].as_str(), ids[1].as_str()]);

    app.get(format!("/api/v1/projects/{}/events/{}", project.id, ids[0]))
        .token(&token)
        .await
        .assert_ok()
        .assert_json_path("data.event.event_id", ids[0].clone())
        .assert_json_path(
            "data.event.client",
            json!({ "browser": null, "os": null, "device": null }),
        )
        .assert_json_path("data.issue.id", issue);

    // An id with no hyphens also finds the event, as the old Sentry SDKs logged it.
    app.get(format!(
        "/api/v1/projects/{}/events/{}",
        project.id,
        ids[0].replace('-', "")
    ))
    .token(&token)
    .await
    .assert_ok();
    app.get(format!(
        "/api/v1/projects/{}/events/00000000-0000-4000-8000-000000000000",
        project.id
    ))
    .token(&token)
    .await
    .assert_status(404);

    Ok(())
}

#[laravel::test]
async fn the_releases(app: Application) -> laravel::Result<()> {
    let (user, _, project) = workspace(Role::Owner).await?;
    add_release(project.id, "1.0.0").await?;
    let token = token(&user, &["releases:read"]).await;

    app.get(format!("/api/v1/projects/{}/releases", project.id))
        .token(&token)
        .await
        .assert_ok()
        .assert_json_path("data.0.version", "1.0.0")
        .assert_json_path("data.0.new_issues", 0)
        .assert_json_missing_path("data.0.released_at")
        .assert_json_path("meta.next_cursor", Value::Null);

    Ok(())
}

fn limited_app() -> Application {
    app::testing::configure()
        .with_env("MOTHTRAP_API_RATE_LIMIT", "2")
        .create()
}

#[laravel::test(app = limited_app)]
async fn the_rate_limit(app: Application) -> laravel::Result<()> {
    let (user, _, _) = workspace(Role::Owner).await?;
    let token = token(&user, &api_tokens::PRODUCT).await;

    app.get("/api/v1/projects").token(&token).await.assert_ok();
    app.get("/api/v1/projects").token(&token).await.assert_ok();
    app.get("/api/v1/projects")
        .token(&token)
        .await
        .assert_status(429)
        .assert_header_present("retry-after")
        .assert_header("x-ratelimit-limit", "2")
        .assert_json_path("message", "Too Many Attempts.");

    Ok(())
}

#[laravel::test]
async fn repeated_bad_tokens_from_one_address_get_429(app: Application) -> laravel::Result<()> {
    let (user, _, _) = workspace(Role::Owner).await?;
    let valid = token(&user, &["projects:read"]).await;
    let scanner: std::net::IpAddr = "203.0.113.7".parse().expect("an address");

    for attempt in 0..60 {
        let response = app
            .get("/api/v1/projects")
            .with_ip(scanner)
            .token(format!("1|guess-{attempt}"))
            .await;
        assert_eq!(response.status(), 401, "attempt {attempt}");
    }

    // The address is blocked, also for MCP and also with a valid token: the check comes before the
    // token lookup.
    app.get("/api/v1/projects")
        .with_ip(scanner)
        .token("1|guess-61")
        .await
        .assert_status(429)
        .assert_header_present("retry-after");
    app.get("/api/v1/projects")
        .with_ip(scanner)
        .token(&valid)
        .await
        .assert_status(429);
    app.post("/mcp")
        .with_ip(scanner)
        .token("1|guess-62")
        .header("content-type", "application/json")
        .body(r#"{"jsonrpc":"2.0","id":1,"method":"ping"}"#)
        .await
        .assert_status(429);

    // Another address and a request with no token are not blocked.
    app.get("/api/v1/projects").token(&valid).await.assert_ok();
    app.get("/api/v1/projects").with_ip(scanner).await.assert_status(401);

    // After one minute the address can try again.
    app.travel(61.seconds());
    app.get("/api/v1/projects")
        .with_ip(scanner)
        .token(&valid)
        .await
        .assert_ok();

    Ok(())
}

/// One host can use each address of its IPv6 /64 network.
#[laravel::test]
async fn the_addresses_of_one_ipv6_network_share_the_limit_of_bad_tokens(app: Application) {
    let guess = |address: String| {
        app.get("/api/v1/projects")
            .with_ip(address.parse::<std::net::IpAddr>().expect("an address"))
            .token("1|guess")
    };

    for host in 1..=60 {
        guess(format!("2001:db8:1:2::{host:x}")).await.assert_status(401);
    }

    guess("2001:db8:1:2:ffff::1".to_owned()).await.assert_status(429);
    guess("2001:db8:1:3::1".to_owned()).await.assert_status(401);
}

fn database_cache_app() -> Application {
    app::testing::configure().with_env("CACHE_STORE", "database").create()
}

/// The INSERT, UPDATE and DELETE statements of the app after `listen_for_writes`.
type Writes = std::sync::Arc<std::sync::Mutex<Vec<String>>>;

fn listen_for_writes() -> Writes {
    let writes = Writes::default();
    let sink = std::sync::Arc::clone(&writes);
    db::listen(move |query| {
        let sql = query.sql.trim_start().to_lowercase();
        if ["insert", "update", "delete", "replace"]
            .iter()
            .any(|verb| sql.starts_with(verb))
        {
            sink.lock().unwrap().push(sql);
        }
    });

    writes
}

fn take(writes: &Writes) -> Vec<String> {
    std::mem::take(&mut *writes.lock().unwrap())
}

/// One request with a token writes to the database at most one time, also with the database cache
/// of the image: the rate limits of the token routes are in the memory of the process, and the
/// guard writes `last_used_at` at most one time each minute for each token. Before, each request
/// wrote the rate limit to the cache tables and `last_used_at`, so 3 or 4 commits waited behind the
/// commits of the ingest on Postgres.
#[laravel::test(app = database_cache_app)]
async fn a_token_request_writes_to_the_database_at_most_one_time(app: Application) -> laravel::Result<()> {
    let (user, _, project) = workspace(Role::Owner).await?;
    let token = token(&user, &api_tokens::PRODUCT).await;
    let issues = format!("/api/v1/projects/{}/issues", project.id);
    let writes = listen_for_writes();

    // The first request writes `last_used_at`, and nothing else.
    app.get(&issues).token(&token).await.assert_ok();
    let first = take(&writes);
    assert_eq!(first.len(), 1, "{first:?}");
    assert!(first[0].contains("personal_access_tokens"), "{first:?}");

    // In the same minute, nothing changes, so the API and MCP requests write nothing.
    app.travel(30.seconds());
    app.get(&issues).token(&token).await.assert_ok();
    app.post("/mcp")
        .token(&token)
        .header("accept", "application/json, text/event-stream")
        .json(json!({ "jsonrpc": "2.0", "id": 1, "method": "ping" }))
        .await
        .assert_ok();
    assert_eq!(take(&writes), Vec::<String>::new());

    // A token that is not valid writes nothing either.
    app.get(&issues).token("1|not-a-token").await.assert_status(401);
    assert_eq!(take(&writes), Vec::<String>::new());

    // One minute after the last write, the guard writes `last_used_at` again.
    app.travel(31.seconds());
    app.get(&issues).token(&token).await.assert_ok();
    assert_eq!(take(&writes).len(), 1);
    let used = PersonalAccessToken::find(token_id(&token))
        .await?
        .expect("the token row");
    assert_eq!(
        used.last_used_at.map(laravel::time::Timestamp::as_second),
        Some(laravel::now().timestamp().as_second())
    );

    Ok(())
}

/// The database holds only the digest of a server key. No answer and no page has the digest.
#[laravel::test]
async fn no_answer_and_no_page_holds_the_digest_of_a_server_key(app: Application) -> laravel::Result<()> {
    let (user, _, project) = workspace(Role::Owner).await?;
    let stored = ProjectKey::query()
        .filter(ProjectKey::project_id.eq(project.id) & ProjectKey::scope.eq(KeyScope::Server))
        .first()
        .await?
        .expect("the server key")
        .public_key;
    assert!(stored.starts_with("mts_"));
    let token = token(&user, &["projects:read", "projects:write"]).await;

    for url in [
        "/api/v1/projects".to_owned(),
        format!("/api/v1/projects/{}", project.id),
    ] {
        let text = app.get(&url).token(&token).await.assert_ok().text();

        assert!(!text.contains(stored.as_str()), "{url}");
        assert!(!text.contains(":sha256:"), "{url}");
    }

    for url in [
        format!("/projects/{}/keys", project.id),
        format!("/projects/{}/first-event", project.id),
    ] {
        let text = app.get(&url).acting_as(&user).await.assert_ok().text();

        assert!(!text.contains(stored.as_str()), "{url}");
        assert!(!text.contains(":sha256:"), "{url}");
    }

    Ok(())
}

/// The `OpenAPI` document, and the checks of an answer against it.
struct OpenApi(Value);

impl OpenApi {
    fn read() -> Self {
        Self(serde_json::from_str(include_str!("../docs/api/openapi.json")).expect("openapi.json is JSON"))
    }

    /// The faults of the body of `GET path`: a field with another type, a missing field and a field
    /// that the document does not have.
    fn faults(&self, path: &str, body: &Value) -> Vec<String> {
        let schema = &self.0["paths"][path]["get"]["responses"]["200"]["content"]["application/json"]["schema"];
        if !schema.is_object() {
            return vec![format!("{path}: not in the document")];
        }
        let mut faults = Vec::new();
        self.check(schema, body, path, &mut faults);
        faults.sort();
        faults.dedup();

        faults
    }

    fn check(&self, schema: &Value, value: &Value, at: &str, faults: &mut Vec<String>) {
        if let Some(name) = schema["$ref"].as_str() {
            let target = self.0.pointer(name.trim_start_matches('#'));
            return self.check(target.expect("the reference exists"), value, at, faults);
        }

        let kind = match value {
            Value::Null => "null",
            Value::Bool(_) => "boolean",
            Value::Number(number) if number.is_f64() => "number",
            Value::Number(_) => "integer",
            Value::String(_) => "string",
            Value::Array(_) => "array",
            Value::Object(_) => "object",
        };
        let is_kind = |name: &Value| name == kind || (name == "number" && kind == "integer");
        let fits = match &schema["type"] {
            Value::Null => true,
            Value::Array(names) => names.iter().any(is_kind),
            name => is_kind(name),
        };
        if !fits {
            faults.push(format!("{at}: {kind}, not {}", schema["type"]));
            return;
        }
        if schema["enum"].as_array().is_some_and(|values| !values.contains(value)) {
            faults.push(format!("{at}: {value} is not in the enum"));
        }

        match value {
            Value::Array(items) => {
                for item in items {
                    self.check(&schema["items"], item, &format!("{at}[]"), faults);
                }
            }
            Value::Object(fields) => {
                for name in schema["required"].as_array().into_iter().flatten() {
                    let name = name.as_str().unwrap_or_default();
                    if !fields.contains_key(name) {
                        faults.push(format!("{at}.{name}: missing"));
                    }
                }
                for (name, field) in fields {
                    let known = &schema["properties"][name];
                    if known.is_object() {
                        self.check(known, field, &format!("{at}.{name}"), faults);
                    } else if schema["properties"].is_object() && schema["additionalProperties"].is_null() {
                        faults.push(format!("{at}.{name}: not in the document"));
                    }
                }
            }
            _ => {}
        }
    }
}

/// The document tells the types that the server sends. A generated client breaks on a wrong type.
#[laravel::test]
async fn the_openapi_types_are_the_types_of_the_answers(app: Application) -> laravel::Result<()> {
    let (owner, organization, mut project) = workspace(Role::Owner).await?;
    update!(project {
        scrub_rules: Some(json!(["iban"]))
    })
    .await?;
    let channel = create!(app::models::NotificationChannel {
        organization_id: organization.id,
        channel_type: "slack",
        name: "General",
        config: json!({ "url": "https://hooks.slack.com/services/x" }),
    })
    .await?;
    let now = app::support::utc::now();
    db::table("project_event_losses")
        .insert(values! { project_id: project.id, hour: now, reason: "invalid", count: 2, last_at: now })
        .await?;
    let token = token(&owner, &["projects:write", "issues:write"]).await;
    app.post(format!("/api/v1/projects/{}/alert-rules", project.id))
        .token(&token)
        .json(
            json!({ "name": "Storm", "trigger": "threshold", "threshold_count": 5, "threshold_window_minutes": 1,
            "environment": "production", "min_level": "error", "channel_ids": [channel.id] }),
        )
        .await
        .assert_status(201);

    let mut paths = Vec::new();
    for name in ["", "/health", "/members", "/channels", "/alert-rules"] {
        paths.push((
            format!("/projects/{{project}}{name}"),
            format!("/projects/{}{name}", project.id),
        ));
    }
    paths.push(("/projects".to_owned(), "/projects".to_owned()));
    for name in [
        "rustybar-laravel-request",
        "laravel-queue-job",
        "python-chained-exception",
        "rustybar-vue-error",
        "message-only",
    ] {
        let mut payload = fixture(name);
        if name == "rustybar-laravel-request" {
            payload["request"]["data"] = json!({ "items": [1, 2] });
        }
        if name == "message-only" {
            payload["contexts"]["command"] = json!({ "name": "queue:work", "exit_code": 1 });
            payload["contexts"]["framework"] = json!({ "name": "laravel", "version": "13.0.0" });
        }
        let issue = create_issue(project.id, NewIssue::titled(name)).await?;
        let (event, event_id) = create_event(issue, payload).await?;
        add_tag(event, "browser", "Chrome").await?;
        paths.push(("/issues/{issue}".to_owned(), format!("/issues/{issue}")));
        paths.push((
            "/projects/{project}/events/{event}".to_owned(),
            format!("/projects/{}/events/{event_id}", project.id),
        ));
    }
    paths.push((
        "/projects/{project}/issues".to_owned(),
        format!("/projects/{}/issues", project.id),
    ));

    let document = OpenApi::read();
    let mut faults = Vec::new();
    for (path, url) in paths {
        let response = app.get(format!("/api/v1{url}")).token(&token).await;
        faults.extend(document.faults(&path, &response.assert_ok().json()));
    }
    faults.sort();
    faults.dedup();
    assert!(faults.is_empty(), "{faults:#?}");

    Ok(())
}

/// An event of another project exists, but not under this project or this issue.
#[laravel::test]
async fn an_event_of_another_project_is_not_found(app: Application) -> laravel::Result<()> {
    let (user, organization, project) = workspace(Role::Owner).await?;
    let issue = create_issue(project.id, NewIssue::default()).await?;
    let sibling = app::actions::create_project::create_project(&organization, "Sibling", None).await?;
    let other_issue = create_issue(sibling.id, NewIssue::default()).await?;
    let (_, other_event) = create_event(other_issue, fixture("message-only")).await?;
    let token = token(&user, &["issues:read"]).await;

    app.get(format!("/api/v1/projects/{}/events/{other_event}", sibling.id))
        .token(&token)
        .await
        .assert_ok();
    for url in [
        format!("/api/v1/projects/{}/events/{other_event}", project.id),
        format!("/api/v1/issues/{issue}?event={other_event}"),
    ] {
        app.get(url).token(&token).await.assert_status(404);
    }

    Ok(())
}
