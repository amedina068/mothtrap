//! The filters that find an issue by its user, URL, tags, assignee and time, the job that adds the
//! events of before an upgrade to the search, and the removal of the values.

mod support;

use app::actions::prune_events::prune_events;
use app::ingest::store::{index_old_events, reopen_backfill};
use app::models::{IssueId, ProjectId, Role, User};
use app::services::api_tokens;
use laravel::db::{self, AssertSqlSafe, Driver, col, values};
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
async fn the_job_reads_the_events_of_an_old_server_after_a_return_to_it(app: Application) -> laravel::Result<()> {
    let (user, _, project) = workspace(Role::Owner).await?;
    let issue = create_issue(project.id, NewIssue::default()).await?;
    let token = token(&user).await;

    // A new instance has no old event. Then an old version runs for a time and stores two events.
    old_event(issue, json!({ "id": "1" }), Some("1")).await?;
    old_event(issue, json!({ "id": "2" }), Some("2")).await?;
    assert_eq!(
        found(&app, &token, project.id, "url=/checkout").await,
        Vec::<String>::new()
    );

    reopen_backfill().await?;
    while index_old_events(200).await? {}

    assert_eq!(found(&app, &token, project.id, "url=/checkout").await.len(), 1);
    assert_eq!(values_of("user").await?, ["1", "2"]);

    // Nothing is new, so the next start of the server opens no job.
    reopen_backfill().await?;
    assert!(!index_old_events(200).await?);
    let open: i64 = db::table("search_backfill")
        .filter(col("finished_at").is_null())
        .count()
        .await? as i64;
    assert_eq!(open, 0);

    Ok(())
}

/// A step reads its position and then writes. In between, the start of another server can open the
/// job again for newer events. The step must not write its old position over that range.
#[laravel::test]
async fn a_step_does_not_skip_a_range_that_another_server_opened(_app: Application) -> laravel::Result<()> {
    let (_, _, project) = workspace(Role::Owner).await?;
    let issue = create_issue(project.id, NewIssue::default()).await?;
    old_event(issue, json!({ "id": "1" }), Some("1")).await?;
    // An old version wrote no term.
    db::table("issue_terms").delete().await?;
    db::query!("UPDATE search_backfill SET finished_at = NULL")
        .update()
        .await?;
    // The other server: its write comes while the step writes the search rows.
    let reopen = "UPDATE search_backfill SET end_event_id = 1000000, before_event_id = 1000000, finished_at = NULL";
    let trigger = match db::default_connection()?.driver() {
        Driver::Postgres => vec![
            format!(
                "CREATE FUNCTION reopen_job() RETURNS trigger LANGUAGE plpgsql AS 'BEGIN {reopen}; RETURN NEW; END'"
            ),
            "CREATE TRIGGER reopen_job AFTER INSERT ON issue_terms FOR EACH ROW EXECUTE FUNCTION reopen_job()"
                .to_owned(),
        ],
        _ => vec![format!(
            "CREATE TRIGGER reopen_job AFTER INSERT ON issue_terms BEGIN {reopen}; END"
        )],
    };
    for sql in trigger {
        db::default_connection()?.query(AssertSqlSafe(sql)).unprepared().await?;
    }

    assert!(index_old_events(200).await?, "the job has more to read");

    let open = db::table("search_backfill")
        .filter(col("before_event_id").eq(1_000_000))
        .filter(col("finished_at").is_null())
        .count()
        .await?;
    assert_eq!(open, 1);

    Ok(())
}

#[laravel::test]
async fn a_rest_answer_tells_that_old_errors_are_not_in_the_search_yet(app: Application) -> laravel::Result<()> {
    let (user, _, project) = workspace(Role::Owner).await?;
    let token = token(&user).await;
    db::query!(
        "UPDATE search_backfill SET first_event_id = 1, end_event_id = 101, before_event_id = 26, finished_at = NULL"
    )
    .update()
    .await?;
    let meta = async |query: &str| {
        app.get(format!("/api/v1/projects/{}/issues?{query}", project.id))
            .token(&token)
            .await
            .assert_ok()
            .json()["meta"]
            .clone()
    };

    for query in ["user=42", "url=/checkout", "tag=tenant:acme"] {
        assert_eq!(meta(query).await["indexing"], json!(75), "{query}");
    }
    assert_eq!(meta("level=error").await.get("indexing"), None);

    db::query!("UPDATE search_backfill SET finished_at = CURRENT_TIMESTAMP")
        .update()
        .await?;
    assert_eq!(meta("user=42").await.get("indexing"), None);

    Ok(())
}

#[laravel::test]
async fn an_empty_search_by_user_tells_that_the_project_has_no_user(app: Application) -> laravel::Result<()> {
    let (user, _, project) = workspace(Role::Owner).await?;
    let issue = create_issue(project.id, NewIssue::default()).await?;
    let meta = async || {
        let page = app
            .get(format!("/projects/{}/issues?user=42", project.id))
            .acting_as(&user)
            .await
            .assert_inertia();
        page.prop("issues.meta").cloned().expect("the list has its meta")
    };

    let setup = meta().await["user_setup"].as_str().unwrap_or_default().to_owned();
    assert!(setup.ends_with("#identify-the-user"), "{setup}");
    term(project.id, issue, "user", "7").await?;
    assert_eq!(meta().await.get("user_setup"), None);

    Ok(())
}

#[laravel::test]
async fn one_wrong_filter_in_the_url_of_the_page_keeps_the_other_filters(app: Application) -> laravel::Result<()> {
    let (user, _, project) = workspace(Role::Owner).await?;
    let issues = format!("/projects/{}/issues", project.id);

    for (query, kept) in [
        (
            "level=error&to=2027-01-01&from=2027-02-01",
            "from=2027-02-01&level=error",
        ),
        ("level=nope&user=42&sort=users", "sort=users&user=42"),
        (
            "tag%5B%5D=nocolon&tag%5B%5D=os%3ALinux&url=%3Fx&release=1",
            "release=1&tag%5B%5D=os%3ALinux",
        ),
        ("seen=1h&from=2027-01-01", "from=2027-01-01"),
    ] {
        app.get(format!("{issues}?{query}"))
            .acting_as(&user)
            .await
            .assert_redirect_to(format!("{issues}?{kept}"));
    }

    Ok(())
}

#[laravel::test]
async fn the_page_has_the_path_that_the_search_uses(app: Application) -> laravel::Result<()> {
    let (user, _, project) = workspace(Role::Owner).await?;
    let page = app
        .get(format!(
            "/projects/{}/issues?url=https%3A%2F%2Fshop.test%2FOrders%2F5531%2Frefund%3Fx%3D1",
            project.id
        ))
        .acting_as(&user)
        .await
        .assert_inertia();

    assert_eq!(page.prop("filters.url_path"), Some(&json!("/orders/{id}/refund")));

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
