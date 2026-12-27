//! The filters that find an issue by its user, URL, tags, assignee and time, the job that adds the
//! events of before an upgrade to the search, and the removal of the values.

mod support;

use app::actions::prune_events::prune_events;
use app::actions::update_project::remove_email_terms;
use app::ingest::store::index_old_events;
use app::models::{IssueId, ProjectId, Role, User};
use app::services::api_tokens;
use laravel::db::{self, Driver, col, values};
use laravel::testing::prelude::*;
use laravel::time::Timestamp;
use serde_json::{Value, json};
use support::*;

async fn token(user: &User) -> String {
    api_tokens::create_token(user, "agent", &["issues:read".to_owned()], None)
        .await
        .expect("the database answers")
        .expect("the token request is valid")
        .plain_text
}

async fn term(project_id: ProjectId, issue: IssueId, kind: &str, value: &str) -> laravel::Result<()> {
    db::table("issue_terms")
        .insert(values! {
            project_id: project_id,
            issue_id: issue,
            kind: kind,
            value: value,
            last_seen_day: at("2026-12-13 00:00:00"),
        })
        .await?;

    Ok(())
}

/// The titles of the issues that the API lists for the query, by name.
async fn found(app: &Application, token: &str, project_id: ProjectId, query: &str) -> Vec<String> {
    let body = app
        .get(format!("/api/v1/projects/{project_id}/issues?{query}"))
        .token(token)
        .await
        .assert_ok()
        .json();
    let mut titles: Vec<String> = body["data"]
        .as_array()
        .expect("a data list")
        .iter()
        .map(|issue| issue["title"].as_str().unwrap_or_default().to_owned())
        .collect();
    titles.sort();
    titles
}

async fn values_of(kind: &str) -> laravel::Result<Vec<String>> {
    db::table("issue_terms")
        .filter(col("kind").eq(kind))
        .order_by("value")
        .pluck("value")
        .await
}

#[laravel::test]
async fn the_search_finds_issues_by_user_url_tag_and_assignee(app: Application) -> laravel::Result<()> {
    let (user, _, project) = workspace(Role::Owner).await?;
    let pay = create_issue(
        project.id,
        NewIssue {
            assigned_user_id: Some(user.id),
            ..NewIssue::titled("Pay")
        },
    )
    .await?;
    let list = create_issue(project.id, NewIssue::titled("List")).await?;
    let gone = create_issue(
        project.id,
        NewIssue {
            status: "deleted",
            ..NewIssue::titled("Gone")
        },
    )
    .await?;
    for issue in [pay, gone] {
        term(project.id, issue, "user", "42").await?;
        term(project.id, issue, "user", "ana@example.com").await?;
        term(project.id, issue, "path", "/checkout/pay").await?;
        // The tag filter of Postgres reads the tags of the events, and SQLite reads the terms.
        let (event, _) = create_event(issue, json!({})).await?;
        add_tag(event, "tenant", "acme").await?;
    }
    term(project.id, list, "user", "7").await?;
    term(project.id, list, "path", "/users/{id}").await?;
    let token = token(&user).await;
    let me = format!("assignee={}", user.id);

    for (query, expected) in [
        ("user=42", &["Pay"][..]),
        ("user=ANA%40example.com", &["Pay"]),
        ("user=ana", &[]),
        ("url=/checkout", &["Pay"]),
        ("url=checkout/pay", &["Pay"]),
        ("url=https%3A%2F%2Fshop.test%2Fusers%2F9%3Fa%3D1", &["List"]),
        ("url=/", &["List", "Pay"]),
        ("url=/cart", &[]),
        ("tag=tenant:acme", &["Pay"]),
        ("tag=tenant:ACME", &[]),
        ("user=42&url=/users", &[]),
        ("assignee=me", &["Pay"]),
        ("assignee=none", &["List"]),
        (me.as_str(), &["Pay"]),
        ("status=all&user=42", &["Pay"]),
        ("status=all", &["List", "Pay"]),
    ] {
        assert_eq!(found(&app, &token, project.id, query).await, expected, "{query}");
    }

    for (query, name) in [
        ("foo=1", "foo"),
        ("assignee=ana", "assignee"),
        ("seen=2d", "seen"),
        ("url=%3Fa%3D1", "url"),
        ("from=yesterday", "from"),
        ("from=2026-12-02&to=2026-12-01", "to"),
        ("seen=1h&from=2026-12-01", "seen"),
    ] {
        app.get(format!("/api/v1/projects/{}/issues?{query}", project.id))
            .token(&token)
            .await
            .assert_status(422)
            .assert_invalid(&[name]);
    }

    // The page takes the same names, and ignores one that it does not have.
    let page = app
        .get(format!("/projects/{}/issues?assignee=me&utm=x", project.id))
        .acting_as(&user)
        .await
        .assert_inertia();
    assert_eq!(page.prop("filters.assignee"), Some(&json!("me")));
    assert_eq!(page.prop("issues.data.0.title"), Some(&json!("Pay")));

    Ok(())
}

#[laravel::test]
async fn the_time_filters_find_the_issues_with_an_event_in_the_time(app: Application) -> laravel::Result<()> {
    app.travel_to("2026-12-13T10:00:00Z".parse::<Timestamp>()?);
    let (user, _, project) = workspace(Role::Owner).await?;

    for (title, first, last, hours) in [
        (
            "Old",
            "2026-12-01 00:10:00",
            "2026-12-01 00:20:00",
            &["2026-12-01 00:00:00"][..],
        ),
        (
            "Long",
            "2026-12-01 00:10:00",
            "2026-12-13 09:30:00",
            &["2026-12-01 00:00:00", "2026-12-05 10:00:00", "2026-12-13 09:00:00"],
        ),
        (
            "New",
            "2026-12-13 08:00:00",
            "2026-12-13 08:00:00",
            &["2026-12-13 08:00:00"],
        ),
    ] {
        let issue = create_issue(
            project.id,
            NewIssue {
                first_seen: Some(at(first)),
                last_seen: Some(at(last)),
                ..NewIssue::titled(title)
            },
        )
        .await?;

        for hour in hours {
            db::table("issue_hourly_counts")
                .insert(values! { issue_id: issue, project_id: project.id, hour: at(hour), count: 1 })
                .await?;
        }
    }
    let token = token(&user).await;

    for (query, expected) in [
        ("seen=1h", &["Long"][..]),
        ("seen=24h", &["Long", "New"]),
        ("seen=14d", &["Long", "New", "Old"]),
        ("from=2026-12-02", &["Long", "New"]),
        ("to=2026-12-02", &["Long", "Old"]),
        ("from=2026-12-05&to=2026-12-05", &["Long"]),
        ("from=2026-12-05T10:30&to=2026-12-05T10:45", &["Long"]),
        ("from=2026-12-06&to=2026-12-07", &[]),
        ("from=2026-12-13T09:00:00Z&to=2026-12-13T09:59:00Z", &["Long"]),
    ] {
        assert_eq!(found(&app, &token, project.id, query).await, expected, "{query}");
    }

    Ok(())
}

/// An event of the issue as an old version stored it: with no term.
async fn old_event(issue: IssueId, user: Value, user_id: Option<&str>) -> laravel::Result<i64> {
    let payload = json!({ "user": user, "request": { "url": "https://shop.test/checkout/7" } });
    let (event, _) = create_event(issue, payload).await?;
    db::table("events")
        .filter(col("id").eq(event))
        .update(values! { user_id: user_id })
        .await?;

    Ok(event)
}

#[laravel::test]
async fn the_job_adds_the_old_events_to_the_search(app: Application) -> laravel::Result<()> {
    let (user, _, project) = workspace(Role::Owner).await?;
    // The old version counted the user with an id.
    let issue = create_issue(
        project.id,
        NewIssue {
            users_seen: 1,
            ..NewIssue::titled("Pay")
        },
    )
    .await?;
    let first = old_event(issue, json!({ "email": "Ana@example.com" }), None).await?;
    old_event(issue, json!({ "email": "ana@example.com" }), None).await?;
    let last = old_event(issue, json!({ "id": "9", "email": "bo@example.com" }), Some("9")).await?;
    add_tag(first, "tenant", "acme").await?;
    // An old version wrote no term.
    db::table("issue_terms").delete().await?;
    let end = last + 1;
    db::query!(
        "UPDATE search_backfill SET first_event_id = {first}, end_event_id = {end}, before_event_id = {end}, \
         finished_at = NULL"
    )
    .update()
    .await?;
    let token = token(&user).await;

    // Before the job ends, the events give the tags and the ids.
    for (query, expected) in [
        ("tag=tenant:acme", &["Pay"][..]),
        ("user=9", &["Pay"]),
        ("user=ana%40example.com", &[]),
        ("url=/checkout", &[]),
    ] {
        assert_eq!(found(&app, &token, project.id, query).await, expected, "{query}");
    }

    assert!(index_old_events(2).await?);
    assert!(!index_old_events(2).await?);
    assert!(!index_old_events(2).await?);

    assert_eq!(values_of("user").await?, ["9", "ana@example.com", "bo@example.com"]);
    assert_eq!(values_of("path").await?, ["/checkout/{id}"]);
    // The tag filter of Postgres reads `event_tags`, so the table has no tag there.
    let tags: &[&str] = if db::default_connection()?.driver() == Driver::Postgres {
        &[]
    } else {
        &["acme"]
    };
    assert_eq!(values_of("t:tenant").await?, tags);
    let users: i64 = db::table("issues")
        .filter(col("id").eq(issue))
        .value("users_seen")
        .await?
        .expect("the issue exists");
    assert_eq!(users, 2);

    for query in ["tag=tenant:acme", "user=ana%40example.com", "url=/checkout"] {
        assert_eq!(found(&app, &token, project.id, query).await, ["Pay"], "{query}");
    }

    Ok(())
}

#[laravel::test]
async fn a_project_that_hides_email_addresses_removes_them_from_the_search(_app: Application) -> laravel::Result<()> {
    let (_, _, project) = workspace(Role::Owner).await?;
    let issue = create_issue(project.id, NewIssue::default()).await?;

    for value in ["42", "@ana", "ana@example.com", "bo%40example.com"] {
        term(project.id, issue, "user", value).await?;
    }
    term(project.id, issue, "t:owner", "ana@example.com").await?;

    // The switch is off.
    remove_email_terms(project.id).await?;
    assert_eq!(values_of("user").await?.len(), 4);

    db::table("projects")
        .filter(col("id").eq(project.id))
        .update(values! { hide_emails: true })
        .await?;
    remove_email_terms(project.id).await?;

    assert_eq!(values_of("user").await?, ["42", "@ana"]);
    assert_eq!(values_of("t:owner").await?.len(), 1);

    Ok(())
}

#[laravel::test]
async fn the_retention_removes_the_values_with_no_new_event(app: Application) -> laravel::Result<()> {
    app.travel_to("2026-12-13T10:00:00Z".parse::<Timestamp>()?);
    let (_, _, project) = workspace(Role::Owner).await?;
    let issue = create_issue(project.id, NewIssue::default()).await?;
    term(project.id, issue, "user", "new").await?;
    term(project.id, issue, "user", "old").await?;
    term(project.id, issue, "path", "/old").await?;
    db::query!("UPDATE issue_terms SET last_seen_day = '2026-01-01 00:00:00' WHERE value <> 'new'")
        .update()
        .await?;

    prune_events().await?;

    assert_eq!(values_of("user").await?, ["new"]);
    assert_eq!(values_of("path").await?, Vec::<String>::new());

    Ok(())
}
