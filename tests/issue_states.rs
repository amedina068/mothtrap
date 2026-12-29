//! The state changes of an issue (status, release, mute, assignee), the bulk change and the
//! comments. Ported from `ChangeIssueStateTest`, `BulkIssueStateTest`, `IssueActionsTest` and the
//! action tests of `IssuePagesTest` (php-final).

mod support;

use std::sync::{Arc, Mutex};

use app::actions::issues::{self, IssueStateChange};
use app::models::{IssueActivity, IssueId, IssueSignal, Organization, Project, Role, SignalKind, User, UserId};
use app::support::utc;
use laravel::db::{self, col, values};
use laravel::model::create;
use laravel::testing::prelude::*;
use laravel::time::Timestamp;
use support::*;

const NOW: &str = "2026-12-11T10:00:00Z";

struct Setup {
    user: User,
    organization: Organization,
    project: Project,
    issue: IssueId,
}

async fn setup(app: &Application) -> laravel::Result<Setup> {
    app.travel_to(NOW.parse::<Timestamp>()?);
    let (user, organization, project) = workspace(Role::Member).await?;
    let issue = create_issue(
        project.id,
        NewIssue {
            last_release: Some("2026.12.3".into()),
            ..NewIssue::default()
        },
    )
    .await?;

    Ok(Setup {
        user,
        organization,
        project,
        issue,
    })
}

impl Setup {
    fn issue_url(&self, issue: IssueId, action: &str) -> String {
        format!("/projects/{}/issues/{issue}/{action}", self.project.id)
    }

    fn status_url(&self) -> String {
        self.issue_url(self.issue, "status")
    }

    fn assignee_url(&self) -> String {
        self.issue_url(self.issue, "assignee")
    }

    fn bulk_url(&self) -> String {
        format!("/projects/{}/issues/bulk", self.project.id)
    }

    fn page(&self) -> String {
        format!("/projects/{}/issues/{}", self.project.id, self.issue)
    }
}

async fn column<T: db::Decode + Send + Unpin + 'static>(issue: IssueId, name: &str) -> Option<T> {
    db::table("issues")
        .filter(col("id").eq(issue))
        .value::<T>(name)
        .await
        .unwrap()
}

#[laravel::test]
async fn the_status_endpoint_resolves_in_the_next_release(app: Application) -> laravel::Result<()> {
    let s = setup(&app).await?;

    app.post(s.status_url())
        .acting_as(&s.user)
        .from(&s.page())
        .json(json!({ "status": "resolved", "in_next_release": true }))
        .follow_redirects()
        .await
        .assert_inertia()
        .flash(
            "toast",
            json!({ "type": "success", "message": format!("MOTH-{} resolved in the next release after 2026.12.3.", s.issue) }),
        );

    assert_eq!(status_of(s.issue).await?, "resolved");
    assert_eq!(
        column::<String>(s.issue, "resolved_in_release").await.as_deref(),
        Some("2026.12.3")
    );
    assert_eq!(column::<bool>(s.issue, "resolved_in_next_release").await, Some(true));
    assert_eq!(activity_types(s.issue).await?, ["resolved_in_release"]);
    let data: Option<serde_json::Value> = db::table("issue_activity")
        .filter(col("issue_id").eq(s.issue))
        .value("data")
        .await?;
    assert_eq!(data, Some(json!({ "release": "2026.12.3", "next_release": true })));

    Ok(())
}

#[laravel::test]
async fn the_next_release_reads_the_release_in_the_database(app: Application) -> laravel::Result<()> {
    let s = setup(&app).await?;
    db::table("issues")
        .filter(col("id").eq(s.issue))
        .update(db::values! { last_release: "2026.12.4" })
        .await?;

    app.post(s.status_url())
        .acting_as(&s.user)
        .json(json!({ "status": "resolved", "in_next_release": true }))
        .await
        .assert_redirect();

    assert_eq!(
        column::<String>(s.issue, "resolved_in_release").await.as_deref(),
        Some("2026.12.4")
    );

    Ok(())
}

#[laravel::test]
async fn the_status_actions_in_a_row(app: Application) -> laravel::Result<()> {
    let s = setup(&app).await?;

    for (body, status) in [
        (json!({ "status": "unresolved" }), "unresolved"),
        (
            json!({ "status": "muted", "muted_until": "2026-12-12T10:00:00.000Z" }),
            "muted",
        ),
        (json!({ "status": "resolved" }), "resolved"),
        (json!({ "status": "unresolved" }), "unresolved"),
    ] {
        app.post(s.status_url())
            .acting_as(&s.user)
            .json(body)
            .await
            .assert_redirect();
        assert_eq!(status_of(s.issue).await?, status);
    }

    // The first unresolve changes nothing, so it writes no activity row.
    assert_eq!(activity_types(s.issue).await?, ["muted", "resolved", "unresolved"]);

    Ok(())
}

#[laravel::test]
async fn bad_input_is_refused(app: Application) -> laravel::Result<()> {
    let s = setup(&app).await?;
    let refused = [
        (json!({ "status": "resolved_next_release" }), "status"),
        (json!({ "status": "deleted" }), "status"),
        (json!({}), "status"),
        (
            json!({ "status": "muted", "muted_until": "2026-12-11T09:00:00Z" }),
            "muted_until",
        ),
        (
            json!({ "status": "muted", "muted_until": "tomorrow-ish" }),
            "muted_until",
        ),
        (
            json!({ "status": "resolved", "in_release": "x".repeat(201) }),
            "in_release",
        ),
    ];

    for (body, field) in refused {
        app.post(s.status_url())
            .acting_as(&s.user)
            .json(body.clone())
            .await
            .assert_invalid(&[field]);
    }

    app.post(s.status_url())
        .acting_as(&s.user)
        .json(json!({ "status": "resolved", "in_release": "2026.12.3", "in_next_release": true }))
        .await
        .assert_invalid(&["in_release", "in_next_release"]);

    app.post(s.status_url())
        .acting_as(&s.user)
        .json(json!({}))
        .await
        .assert_invalid_messages(&[("status", "Send status, assignee_id, or both.")]);

    assert_eq!(status_of(s.issue).await?, "unresolved");
    assert_eq!(activity_types(s.issue).await?, [] as [String; 0]);

    Ok(())
}

#[laravel::test]
async fn the_next_release_of_an_issue_with_no_release_is_refused(app: Application) -> laravel::Result<()> {
    let s = setup(&app).await?;
    let issue = create_issue(
        s.project.id,
        NewIssue {
            last_release: None,
            ..NewIssue::default()
        },
    )
    .await?;

    app.post(s.issue_url(issue, "status"))
        .acting_as(&s.user)
        .json(json!({ "status": "resolved", "in_next_release": true }))
        .await
        .assert_invalid_messages(&[(
            "in_next_release",
            "The issue has no release. Resolve it with no release.",
        )]);

    assert_eq!(status_of(issue).await?, "unresolved");
    assert_eq!(activity_types(issue).await?, [] as [String; 0]);

    Ok(())
}

#[laravel::test]
async fn mute_until_a_time(app: Application) -> laravel::Result<()> {
    let s = setup(&app).await?;

    app.post(s.status_url())
        .acting_as(&s.user)
        .from(&s.page())
        .json(json!({ "status": "muted", "muted_until": "2026-12-12T10:00:00Z" }))
        .follow_redirects()
        .await
        .assert_inertia()
        .flash("toast.message", format!("MOTH-{} muted.", s.issue));

    let until = column::<Timestamp>(s.issue, "muted_until").await.unwrap();
    assert_eq!(utc::iso(until), "2026-12-12T10:00:00Z");

    let data: Option<serde_json::Value> = db::table("issue_activity")
        .filter(col("issue_id").eq(s.issue))
        .value("data")
        .await?;
    assert_eq!(data, Some(json!({ "until": "2026-12-12T10:00:00Z" })));

    Ok(())
}

/// The end of a mute with a time says how many events came, sends one signal to the alert rules, and
/// leaves nothing of the mute.
#[laravel::test]
async fn the_end_of_a_mute_with_a_time_tells_the_rules_and_the_page(app: Application) -> laravel::Result<()> {
    let s = setup(&app).await?;
    create_event(s.issue, fixture("laravel-queue-job")).await?;
    let (_, newest) = create_event(s.issue, fixture("laravel-queue-job")).await?;
    set_times_seen(s.issue, 100).await?;
    let mute = json!({ "status": "muted", "muted_until": "2026-12-11T11:00:00Z" });
    for seen in [100, 137] {
        set_times_seen(s.issue, seen).await?;
        // The second request has the same mute, so its count does not start again.
        app.post(s.status_url())
            .acting_as(&s.user)
            .json(mute.clone())
            .await
            .assert_redirect();
    }
    assert_eq!(column::<i64>(s.issue, "mute_baseline").await, Some(100));

    let pair = [(s.issue, s.project.id)];
    assert_eq!(app::actions::unmute_issues::unmute_due(&pair).await?, 0);
    app.travel_to("2026-12-11T11:00:00Z".parse::<Timestamp>()?);
    assert_eq!(app::actions::unmute_issues::unmute_due(&pair).await?, 1);
    assert_eq!(status_of(s.issue).await?, "unresolved");
    assert_no_mute_end(s.issue, "the end of the mute").await;

    let mut ended = json!({ "condition": "date", "count": 37, "muted_at": "2026-12-11T10:00:00Z" });
    let signal = IssueSignal::query()
        .filter(IssueSignal::issue_id.eq(s.issue))
        .sole()
        .await?;
    assert_eq!(signal.kind, SignalKind::Regression);
    assert_eq!(signal.event_id.map(|id| id.to_string()), Some(newest.clone()));
    assert_eq!(signal.data, Some(json!({ "mute": ended })));
    ended["event_id"] = json!(newest);
    app.get(s.page())
        .acting_as(&s.user)
        .await
        .assert_inertia()
        .equals("detail.issue.mute_ended", ended);

    Ok(())
}

#[laravel::test]
async fn mute_until_more_events(app: Application) -> laravel::Result<()> {
    let s = setup(&app).await?;
    set_times_seen(s.issue, 40).await?;
    let mute = async |count: i64| {
        app.post(s.status_url())
            .acting_as(&s.user)
            .from(&s.page())
            .json(json!({ "status": "muted", "mute_condition": "events", "mute_count": count }))
            .follow_redirects()
            .await
            .assert_inertia()
            .flash("toast.message", format!("MOTH-{} muted.", s.issue))
            .equals("detail.issue.mute_condition", "events")
            .equals("detail.issue.mute_count", count);
    };

    // The count starts at the counter of the issue.
    mute(100).await;
    assert_eq!(column::<i64>(s.issue, "mute_baseline").await, Some(40));
    assert_eq!(column::<i64>(s.issue, "mute_target").await, Some(100));
    assert_eq!(column::<i64>(s.issue, "mute_usual").await, None);
    assert!(column::<Timestamp>(s.issue, "muted_at").await.is_some());

    // The same mute again does not start the count again. Another count does.
    set_times_seen(s.issue, 42).await?;
    mute(100).await;
    assert_eq!(column::<i64>(s.issue, "mute_baseline").await, Some(40));
    let issue = app::models::Issue::find(s.issue).await?.expect("the issue");
    assert_eq!(issue.mute_progress(), Some(2));
    mute(200).await;
    assert_eq!(column::<i64>(s.issue, "mute_baseline").await, Some(42));

    let data: Vec<Option<serde_json::Value>> = db::table("issue_activity")
        .filter(col("issue_id").eq(s.issue))
        .order_by("id")
        .pluck("data")
        .await?;
    assert_eq!(data.len(), 2, "the repeated mute writes no row");
    assert_eq!(data[0], Some(json!({ "condition": "events", "count": 100 })));

    // A mute with a time has no target, but it counts its events from now.
    app.post(s.status_url())
        .acting_as(&s.user)
        .json(json!({ "status": "muted", "muted_until": "2026-12-12T10:00:00Z" }))
        .await
        .assert_redirect();
    assert_eq!(column::<String>(s.issue, "mute_condition").await, None);
    assert_eq!(column::<i64>(s.issue, "mute_target").await, None);

    // A mute with no end, a resolve and an unresolve each remove the count.
    for body in [
        json!({ "status": "muted" }),
        json!({ "status": "resolved" }),
        json!({ "status": "unresolved" }),
    ] {
        mute(5).await;
        app.post(s.status_url())
            .acting_as(&s.user)
            .json(body.clone())
            .await
            .assert_redirect();
        assert_no_mute_end(s.issue, &body.to_string()).await;
    }

    Ok(())
}

/// "Mute" with no other choice: the issue comes back at 10 times its busiest hour, and at least 50
/// events.
#[laravel::test]
async fn mute_until_it_gets_worse(app: Application) -> laravel::Result<()> {
    let s = setup(&app).await?;
    set_times_seen(s.issue, 40).await?;
    // The busiest hour is 14 days old. One of 31 days ago does not count.
    for (hour, count) in [
        ("2026-11-10 10:00:00", 900),
        ("2026-11-27 03:00:00", 30),
        ("2026-12-11 08:00:00", 7),
    ] {
        db::table("issue_hourly_counts")
            .insert(values! {
                issue_id: s.issue,
                project_id: s.project.id,
                hour: hour,
                count: count,
            })
            .await?;
    }
    let mute = async || {
        app.post(s.status_url())
            .acting_as(&s.user)
            .from(&s.page())
            .json(json!({ "status": "muted", "mute_condition": "worse" }))
            .follow_redirects()
            .await
            .assert_inertia()
            .flash(
                "toast.message",
                format!("MOTH-{} muted. It comes back if it gets worse.", s.issue),
            )
            .equals("detail.issue.mute_condition", "worse")
            .equals("detail.issue.mute_progress", serde_json::Value::Null);
    };

    mute().await;
    assert_eq!(column::<i64>(s.issue, "mute_usual").await, Some(30));
    assert_eq!(column::<i64>(s.issue, "mute_target").await, Some(300));
    assert_eq!(column::<i64>(s.issue, "mute_baseline").await, Some(40));

    // The same mute again writes nothing.
    set_times_seen(s.issue, 90).await?;
    mute().await;
    assert_eq!(column::<i64>(s.issue, "mute_baseline").await, Some(40));
    let rows = db::table("issue_activity")
        .filter(col("issue_id").eq(s.issue))
        .count()
        .await?;
    assert_eq!(rows, 1);

    app.post(s.status_url())
        .acting_as(&s.user)
        .json(json!({ "status": "unresolved" }))
        .await
        .assert_redirect();
    assert_no_mute_end(s.issue, "unresolved").await;

    Ok(())
}

/// An error that started some minutes ago has no full hour. Its last 10 minutes give the usual hour,
/// with the events that have no details, so the same loop does not end the mute at once.
#[laravel::test]
async fn a_mute_of_a_new_loop_uses_the_last_minutes(app: Application) -> laravel::Result<()> {
    let s = setup(&app).await?;
    let now = utc::now();
    let bucket = now.checked_sub(6.minutes())?;
    let old = now.checked_sub(11.minutes())?;
    db::table("issues")
        .filter(col("id").eq(s.issue))
        .update(values! { first_seen: old })
        .await?;
    for (bucket, count) in [(bucket, 200), (old, 5000)] {
        db::table("issue_sampled_counts")
            .insert(values! {
                issue_id: s.issue,
                bucket: bucket,
                level: "error",
                environment: "production",
                count: count,
            })
            .await?;
    }
    let stored = db::table("events")
        .filter(col("issue_id").eq(s.issue) & col("received_at").ge(now.checked_sub(10.minutes())?))
        .count()
        .await?;

    app.post(s.status_url())
        .acting_as(&s.user)
        .json(json!({ "status": "muted", "mute_condition": "worse" }))
        .await
        .assert_redirect();
    let usual = (200 + i64::try_from(stored).expect("a small count")) * 6;
    assert_eq!(column::<i64>(s.issue, "mute_usual").await, Some(usual));
    assert_eq!(column::<i64>(s.issue, "mute_target").await, Some(usual * 10));

    Ok(())
}

/// The page and the list say in which release the issue came back. That release is the one of the newest
/// regression, not the release of the last event.
#[laravel::test]
async fn the_page_and_the_list_say_in_which_release_an_issue_came_back(app: Application) -> laravel::Result<()> {
    let s = setup(&app).await?;
    let list = format!("/projects/{}/issues", s.project.id);
    let expect = async |release: serde_json::Value| {
        app.get(s.page())
            .acting_as(&s.user)
            .await
            .assert_inertia()
            .equals("detail.issue.regressed_in_release", release.clone());
        app.get(list.clone())
            .acting_as(&s.user)
            .await
            .assert_inertia()
            .equals("issues.data.0.regressed_in_release", release);
    };
    expect(json!(null)).await;

    db::table("issues")
        .filter(col("id").eq(s.issue))
        .update(db::values! {
            is_regression: true,
            regressed_at: utc::civil("2026-12-10T08:00:00Z".parse::<Timestamp>()?),
            last_release: "2026.12.9",
        })
        .await?;
    // Another issue has its own regression.
    let other = create_issue(
        s.project.id,
        NewIssue {
            last_seen: Some(utc::civil("2026-12-09T08:00:00Z".parse::<Timestamp>()?)),
            ..NewIssue::titled("Another issue")
        },
    )
    .await?;
    db::table("issues")
        .filter(col("id").eq(other))
        .update(db::values! { is_regression: true })
        .await?;
    for (issue, release) in [
        (s.issue, json!("2026.12.1")),
        (s.issue, json!("2026.12.3")),
        (other, json!("2026.12.4")),
    ] {
        regressed(issue, release).await?;
    }
    expect(json!("2026.12.3")).await;
    app.get(list.clone())
        .acting_as(&s.user)
        .await
        .assert_inertia()
        .equals("issues.data.0.regressed_at", "2026-12-10T08:00:00Z")
        .equals("issues.data.1.regressed_in_release", "2026.12.4");

    // The event of the newest regression had no release. The release of an older one is not true.
    regressed(s.issue, json!(null)).await?;
    expect(json!(null)).await;

    // A resolved issue is not back.
    regressed(s.issue, json!("2026.12.5")).await?;
    expect(json!("2026.12.5")).await;
    app.post(s.status_url())
        .acting_as(&s.user)
        .json(json!({ "status": "resolved" }))
        .await
        .assert_redirect();
    app.get(s.page())
        .acting_as(&s.user)
        .await
        .assert_inertia()
        .equals("detail.issue.regressed_in_release", json!(null));

    Ok(())
}

async fn regressed(issue: IssueId, release: serde_json::Value) -> laravel::Result<()> {
    create!(IssueActivity {
        issue_id: issue,
        user_id: None::<UserId>,
        activity_type: "regressed",
        data: Some(json!({ "event_id": "0194f0c2-0000-7000-8000-000000000001", "release": release })),
    })
    .await?;

    Ok(())
}

/// The issue page says why a muted issue came back, until a person changes the state.
#[laravel::test]
async fn the_page_says_why_a_muted_issue_came_back(app: Application) -> laravel::Result<()> {
    let s = setup(&app).await?;
    let ended = json!({ "condition": "worse", "count": 480, "usual": 40, "muted_at": "2026-12-01T10:00:00Z" });
    create!(IssueActivity {
        issue_id: s.issue,
        user_id: None::<UserId>,
        activity_type: "unmuted",
        data: Some(ended.clone()),
    })
    .await?;
    app.get(s.page())
        .acting_as(&s.user)
        .await
        .assert_inertia()
        .equals("detail.issue.mute_ended", ended);

    for status in ["resolved", "unresolved"] {
        app.post(s.status_url())
            .acting_as(&s.user)
            .json(json!({ "status": status }))
            .await
            .assert_redirect();
        app.get(s.page())
            .acting_as(&s.user)
            .await
            .assert_inertia()
            .equals("detail.issue.mute_ended", serde_json::Value::Null);
    }

    Ok(())
}

async fn set_times_seen(issue: IssueId, times_seen: i64) -> laravel::Result<()> {
    db::table("issues")
        .filter(col("id").eq(issue))
        .update(values! { times_seen: times_seen })
        .await?;

    Ok(())
}

async fn assert_no_mute_end(issue: IssueId, after: &str) {
    for name in ["mute_target", "mute_usual", "mute_baseline"] {
        assert_eq!(column::<i64>(issue, name).await, None, "{name} after {after}");
    }
    assert_eq!(column::<String>(issue, "mute_condition").await, None, "{after}");
    assert!(column::<Timestamp>(issue, "muted_at").await.is_none(), "{after}");
}

#[laravel::test]
async fn a_mute_count_that_is_not_complete_is_refused(app: Application) -> laravel::Result<()> {
    let s = setup(&app).await?;
    let refused = [
        (json!({ "mute_condition": "events" }), "mute_count"),
        (json!({ "mute_count": 5 }), "mute_count"),
        (json!({ "mute_condition": "worse", "mute_count": 5 }), "mute_count"),
        (json!({ "mute_condition": "events", "mute_count": 0 }), "mute_count"),
        (
            json!({ "mute_condition": "events", "mute_count": 1_000_001 }),
            "mute_count",
        ),
        (json!({ "mute_condition": "users", "mute_count": 5 }), "mute_condition"),
        (
            json!({ "mute_condition": "worse", "muted_until": "2026-12-12T10:00:00Z" }),
            "mute_condition",
        ),
    ];

    for (mut body, field) in refused {
        body["status"] = json!("muted");
        for url in [s.status_url(), s.bulk_url()] {
            body["ids"] = json!([s.issue]);
            app.post(url)
                .acting_as(&s.user)
                .json(body.clone())
                .await
                .assert_invalid(&[field]);
        }
    }
    assert_eq!(status_of(s.issue).await?, "unresolved");

    // The bulk change takes the count too.
    app.post(s.bulk_url())
        .acting_as(&s.user)
        .json(json!({ "ids": [s.issue], "status": "muted", "mute_condition": "events", "mute_count": 3 }))
        .await
        .assert_redirect();
    assert_eq!(column::<i64>(s.issue, "mute_target").await, Some(3));

    Ok(())
}

#[laravel::test]
async fn unresolve_keeps_the_regression_and_mute_keeps_the_resolve_time(app: Application) -> laravel::Result<()> {
    let s = setup(&app).await?;

    app.post(s.status_url())
        .acting_as(&s.user)
        .json(json!({ "status": "resolved", "in_release": "2026.12.3" }))
        .await
        .assert_redirect();
    let resolved_at = column::<Timestamp>(s.issue, "resolved_at").await;
    assert!(resolved_at.is_some());

    app.post(s.status_url())
        .acting_as(&s.user)
        .json(json!({ "status": "muted" }))
        .await
        .assert_redirect();
    assert_eq!(column::<Timestamp>(s.issue, "resolved_at").await, resolved_at);
    assert_eq!(
        column::<String>(s.issue, "resolved_in_release").await.as_deref(),
        Some("2026.12.3")
    );

    // The ingest regressed the issue. An unresolve keeps the flag.
    db::table("issues")
        .filter(col("id").eq(s.issue))
        .update(db::values! { is_regression: true })
        .await?;
    app.post(s.status_url())
        .acting_as(&s.user)
        .json(json!({ "status": "unresolved" }))
        .await
        .assert_redirect();

    assert_eq!(column::<bool>(s.issue, "is_regression").await, Some(true));
    assert_eq!(column::<Timestamp>(s.issue, "resolved_at").await, None);

    Ok(())
}

#[laravel::test]
async fn laravel_never_writes_an_ingest_column(app: Application) -> laravel::Result<()> {
    let s = setup(&app).await?;
    let colleague = member_of(&s.organization, Role::Member).await?;
    let before: (i64, i32, Timestamp, Timestamp) = db::table("issues")
        .select(["times_seen", "users_seen", "first_seen", "last_seen"])
        .filter(col("id").eq(s.issue))
        .first()
        .await?
        .unwrap();

    for body in [
        json!({ "status": "resolved" }),
        json!({ "status": "resolved", "in_release": "2026.12.2" }),
        json!({ "status": "resolved", "in_next_release": true }),
        json!({ "status": "unresolved" }),
        json!({ "status": "muted", "muted_until": "2026-12-12T10:00:00Z" }),
        json!({ "assignee_id": colleague.id }),
        json!({ "assignee_id": null }),
    ] {
        app.post(s.status_url())
            .acting_as(&s.user)
            .json(body)
            .await
            .assert_redirect();
    }

    let after: (i64, i32, Timestamp, Timestamp) = db::table("issues")
        .select(["times_seen", "users_seen", "first_seen", "last_seen"])
        .filter(col("id").eq(s.issue))
        .first()
        .await?
        .unwrap();
    assert_eq!(before, after);

    Ok(())
}

#[laravel::test]
async fn status_and_assignee_in_one_change(app: Application) -> laravel::Result<()> {
    let s = setup(&app).await?;
    let colleague = member_of(&s.organization, Role::Member).await?;

    app.post(s.status_url())
        .acting_as(&s.user)
        .json(json!({ "status": "resolved", "assignee_id": colleague.id }))
        .await
        .assert_redirect();

    assert_eq!(status_of(s.issue).await?, "resolved");
    assert_eq!(column::<UserId>(s.issue, "assigned_user_id").await, Some(colleague.id));
    assert_eq!(activity_types(s.issue).await?, ["resolved", "assigned"]);

    Ok(())
}

#[laravel::test]
async fn the_assignee_endpoint_assigns_and_removes(app: Application) -> laravel::Result<()> {
    let s = setup(&app).await?;
    let colleague = member_of(&s.organization, Role::Member).await?;

    app.post(s.assignee_url())
        .acting_as(&s.user)
        .from(&s.page())
        .json(json!({ "assignee_id": colleague.id }))
        .follow_redirects()
        .await
        .assert_inertia()
        .flash("toast.message", format!("MOTH-{} assigned.", s.issue));
    assert_eq!(column::<UserId>(s.issue, "assigned_user_id").await, Some(colleague.id));

    app.post(s.assignee_url())
        .acting_as(&s.user)
        .from(&s.page())
        .json(json!({ "assignee_id": null }))
        .follow_redirects()
        .await
        .assert_inertia()
        .flash("toast.message", format!("Assignee removed from MOTH-{}.", s.issue));
    assert_eq!(column::<UserId>(s.issue, "assigned_user_id").await, None);

    assert_eq!(activity_types(s.issue).await?, ["assigned", "unassigned"]);
    let data: Option<serde_json::Value> = db::table("issue_activity")
        .filter(col("issue_id").eq(s.issue))
        .order_by("id")
        .value("data")
        .await?;
    assert_eq!(
        data,
        Some(json!({ "assignee_id": colleague.id, "assignee_name": colleague.name }))
    );

    Ok(())
}

#[laravel::test]
async fn a_missing_user_and_a_non_member_get_the_same_error(app: Application) -> laravel::Result<()> {
    let s = setup(&app).await?;
    let stranger = User::factory().create().await?;
    let message = "The assignee must be a member of the organization of the project.";

    for id in [UserId::new(999_999), stranger.id] {
        app.post(s.assignee_url())
            .acting_as(&s.user)
            .json(json!({ "assignee_id": id }))
            .await
            .assert_invalid_messages(&[("assignee_id", message)]);
    }

    assert_eq!(column::<UserId>(s.issue, "assigned_user_id").await, None);
    assert_eq!(activity_types(s.issue).await?, [] as [String; 0]);

    Ok(())
}

#[laravel::test]
async fn undo_of_an_assign_to_a_user_who_left_is_refused(app: Application) -> laravel::Result<()> {
    let s = setup(&app).await?;
    let leaver = member_of(&s.organization, Role::Member).await?;
    let colleague = member_of(&s.organization, Role::Member).await?;
    app.post(s.assignee_url())
        .acting_as(&s.user)
        .json(json!({ "assignee_id": colleague.id }))
        .await
        .assert_redirect();
    db::table("organization_user")
        .filter(col("user_id").eq(leaver.id))
        .delete()
        .await?;

    app.post(s.assignee_url())
        .acting_as(&s.user)
        .json(json!({ "assignee_id": leaver.id }))
        .await
        .assert_invalid(&["assignee_id"]);

    assert_eq!(column::<UserId>(s.issue, "assigned_user_id").await, Some(colleague.id));
    assert_eq!(activity_types(s.issue).await?, ["assigned"]);

    Ok(())
}

#[laravel::test]
async fn undo_after_another_user_changed_the_status_wins(app: Application) -> laravel::Result<()> {
    let s = setup(&app).await?;
    let colleague = member_of(&s.organization, Role::Member).await?;

    app.post(s.status_url())
        .acting_as(&s.user)
        .json(json!({ "status": "resolved" }))
        .await;
    app.post(s.status_url())
        .acting_as(&colleague)
        .json(json!({ "status": "muted" }))
        .await;
    app.post(s.status_url())
        .acting_as(&s.user)
        .json(json!({ "status": "unresolved" }))
        .await;

    assert_eq!(status_of(s.issue).await?, "unresolved");
    assert_eq!(activity_types(s.issue).await?, ["resolved", "muted", "unresolved"]);

    Ok(())
}

#[laravel::test]
async fn a_user_of_another_organization_gets_404_before_validation(app: Application) -> laravel::Result<()> {
    let s = setup(&app).await?;
    let (stranger, _, other_project) = workspace(Role::Owner).await?;

    for body in [json!({ "status": "resolved" }), json!({ "status": "not-a-status" })] {
        app.post(s.status_url())
            .acting_as(&stranger)
            .json(body.clone())
            .await
            .assert_not_found();
        app.post(s.assignee_url())
            .acting_as(&stranger)
            .json(body.clone())
            .await
            .assert_not_found();
        app.post(s.issue_url(s.issue, "comments"))
            .acting_as(&stranger)
            .json(json!({ "body": "A note" }))
            .await
            .assert_not_found();
        app.post(s.bulk_url())
            .acting_as(&stranger)
            .json(json!({ "ids": [s.issue], "status": "resolved" }))
            .await
            .assert_not_found();
    }

    // An issue of another project in the URL of this project answers 404 too.
    let foreign = create_issue(other_project.id, NewIssue::default()).await?;
    app.post(s.issue_url(foreign, "status"))
        .acting_as(&s.user)
        .json(json!({ "status": "resolved" }))
        .await
        .assert_not_found();

    assert_eq!(status_of(s.issue).await?, "unresolved");
    assert_eq!(status_of(foreign).await?, "unresolved");

    Ok(())
}

#[laravel::test]
async fn bulk_resolves_the_issues_of_the_project_and_ignores_other_ids(app: Application) -> laravel::Result<()> {
    let s = setup(&app).await?;
    let second = create_issue(s.project.id, NewIssue::default()).await?;
    let third = create_issue(s.project.id, NewIssue::default()).await?;
    let (_, _, other_project) = workspace(Role::Owner).await?;
    let foreign = create_issue(other_project.id, NewIssue::default()).await?;

    app.post(s.bulk_url())
        .acting_as(&s.user)
        .from(&format!("/projects/{}/issues", s.project.id))
        .json(json!({ "ids": [s.issue, second, third, foreign], "status": "resolved" }))
        .follow_redirects()
        .await
        .assert_inertia()
        .flash("toast", json!({ "type": "success", "message": "3 issues resolved." }));

    for issue in [s.issue, second, third] {
        assert_eq!(status_of(issue).await?, "resolved");
        assert_eq!(activity_types(issue).await?, ["resolved"]);
    }

    assert_eq!(status_of(foreign).await?, "unresolved");
    assert_eq!(activity_types(foreign).await?, [] as [String; 0]);

    Ok(())
}

#[laravel::test]
async fn bulk_mutes_unresolves_assigns_and_removes_the_assignee(app: Application) -> laravel::Result<()> {
    let s = setup(&app).await?;
    let second = create_issue(s.project.id, NewIssue::default()).await?;
    let colleague = member_of(&s.organization, Role::Member).await?;
    let list = format!("/projects/{}/issues", s.project.id);
    let ids = json!([s.issue, second]);

    for (body, message) in [
        (
            json!({ "ids": ids, "status": "muted", "muted_until": "2026-12-12T10:00:00Z" }),
            "2 issues muted.",
        ),
        (json!({ "ids": ids, "status": "unresolved" }), "2 issues unresolved."),
        (json!({ "ids": ids, "assignee_id": colleague.id }), "2 issues assigned."),
        (
            json!({ "ids": [second], "assignee_id": null }),
            "Assignee removed from 1 issue.",
        ),
    ] {
        app.post(s.bulk_url())
            .acting_as(&s.user)
            .from(&list)
            .json(body)
            .follow_redirects()
            .await
            .assert_inertia()
            .flash("toast.message", message);
    }

    assert_eq!(column::<UserId>(s.issue, "assigned_user_id").await, Some(colleague.id));
    assert_eq!(column::<UserId>(second, "assigned_user_id").await, None);
    assert_eq!(
        activity_types(second).await?,
        ["muted", "unresolved", "assigned", "unassigned"]
    );

    Ok(())
}

#[laravel::test]
async fn the_bulk_change_is_one_transaction(app: Application) -> laravel::Result<()> {
    let s = setup(&app).await?;
    let no_release = create_issue(
        s.project.id,
        NewIssue {
            last_release: None,
            ..NewIssue::default()
        },
    )
    .await?;

    app.post(s.bulk_url())
        .acting_as(&s.user)
        .json(json!({ "ids": [s.issue, no_release], "status": "resolved", "in_next_release": true }))
        .await
        .assert_invalid(&["in_next_release"]);

    assert_eq!(status_of(s.issue).await?, "unresolved");
    assert_eq!(activity_types(s.issue).await?, [] as [String; 0]);

    Ok(())
}

#[laravel::test]
async fn the_bulk_request_takes_1_to_100_integer_ids(app: Application) -> laravel::Result<()> {
    let s = setup(&app).await?;
    let mut hundred: Vec<i64> = (1_000_001..1_000_100).collect();
    hundred.push(s.issue.get());
    let mut too_many = hundred.clone();
    too_many.push(1_000_200);

    for (ids, field) in [
        (json!([]), "ids"),
        (json!(null), "ids"),
        (json!(too_many), "ids"),
        (json!([1, "abc"]), "ids.1"),
        (json!([1, 1.5]), "ids.1"),
    ] {
        app.post(s.bulk_url())
            .acting_as(&s.user)
            .json(json!({ "ids": ids, "status": "resolved" }))
            .await
            .assert_invalid(&[field]);
    }

    assert_eq!(activity_types(s.issue).await?, [] as [String; 0]);

    app.post(s.bulk_url())
        .acting_as(&s.user)
        .from(&format!("/projects/{}/issues", s.project.id))
        .json(json!({ "ids": hundred, "status": "resolved" }))
        .follow_redirects()
        .await
        .assert_inertia()
        .flash("toast.message", "1 issue resolved.");

    Ok(())
}

#[laravel::test]
async fn a_duplicate_id_changes_the_issue_one_time(app: Application) -> laravel::Result<()> {
    let s = setup(&app).await?;

    app.post(s.bulk_url())
        .acting_as(&s.user)
        .from(&format!("/projects/{}/issues", s.project.id))
        .json(json!({ "ids": [s.issue, s.issue], "status": "resolved" }))
        .follow_redirects()
        .await
        .assert_inertia()
        .flash("toast.message", "1 issue resolved.");

    assert_eq!(activity_types(s.issue).await?, ["resolved"]);

    Ok(())
}

#[laravel::test]
async fn the_old_bulk_verbs_are_refused(app: Application) -> laravel::Result<()> {
    let s = setup(&app).await?;

    app.post(s.bulk_url())
        .acting_as(&s.user)
        .json(json!({ "ids": [s.issue], "action": "resolve" }))
        .await
        .assert_invalid(&["status"]);
    app.post(s.bulk_url())
        .acting_as(&s.user)
        .json(json!({ "ids": [s.issue], "status": "resolve" }))
        .await
        .assert_invalid(&["status"]);

    assert_eq!(status_of(s.issue).await?, "unresolved");

    Ok(())
}

#[laravel::test]
async fn a_non_member_assignee_in_bulk_changes_nothing(app: Application) -> laravel::Result<()> {
    let s = setup(&app).await?;
    let stranger = User::factory().create().await?;

    app.post(s.bulk_url())
        .acting_as(&s.user)
        .json(json!({ "ids": [s.issue], "assignee_id": stranger.id }))
        .await
        .assert_invalid(&["assignee_id"]);

    assert_eq!(column::<UserId>(s.issue, "assigned_user_id").await, None);
    assert_eq!(activity_types(s.issue).await?, [] as [String; 0]);

    Ok(())
}

#[laravel::test]
async fn a_comment_is_trimmed_and_writes_one_activity_row(app: Application) -> laravel::Result<()> {
    let s = setup(&app).await?;

    app.post(s.issue_url(s.issue, "comments"))
        .acting_as(&s.user)
        .from(&s.page())
        .json(json!({ "body": "  The customer has no email. Fix in the import.  " }))
        .await
        .assert_redirect_back();

    let (id, body, user_id): (i64, String, UserId) = db::table("issue_comments")
        .select(["id", "body", "user_id"])
        .filter(col("issue_id").eq(s.issue))
        .first()
        .await?
        .unwrap();
    assert_eq!(body, "The customer has no email. Fix in the import.");
    assert_eq!(user_id, s.user.id);
    assert_eq!(activity_types(s.issue).await?, ["commented"]);

    let data: Option<serde_json::Value> = db::table("issue_activity")
        .filter(col("issue_id").eq(s.issue))
        .value("data")
        .await?;
    assert_eq!(data, Some(json!({ "comment_id": id })));

    Ok(())
}

#[laravel::test]
async fn a_comment_has_1_to_10000_characters(app: Application) -> laravel::Result<()> {
    let s = setup(&app).await?;
    let url = s.issue_url(s.issue, "comments");

    for body in [json!("   "), json!(null), json!("x".repeat(10_001))] {
        app.post(&url)
            .acting_as(&s.user)
            .json(json!({ "body": body }))
            .await
            .assert_invalid(&["body"]);
    }

    // The limit counts characters, not bytes.
    app.post(&url)
        .acting_as(&s.user)
        .json(json!({ "body": "é".repeat(10_000) }))
        .await
        .assert_redirect();

    let count = db::table("issue_comments")
        .filter(col("issue_id").eq(s.issue))
        .count()
        .await?;
    assert_eq!(count, 1);

    Ok(())
}

#[laravel::test]
async fn the_comment_action_refuses_a_user_of_another_organization(app: Application) -> laravel::Result<()> {
    let s = setup(&app).await?;
    let stranger = User::factory().create().await?;

    let result = issues::comment(&s.project, s.issue, &stranger, "A note").await;

    assert!(result.is_err());
    assert_eq!(db::table("issue_comments").count().await?, 0);
    assert_eq!(activity_types(s.issue).await?, [] as [String; 0]);

    Ok(())
}

/// The cached issue totals of the project reset one time for a change of many issues.
#[laravel::test]
async fn a_bulk_change_resets_the_cached_totals_one_time(app: Application) -> laravel::Result<()> {
    let s = setup(&app).await?;
    let second = create_issue(s.project.id, NewIssue::default()).await?;
    let third = create_issue(s.project.id, NewIssue::default()).await?;
    let version_key = format!("project:{}:issues:version", s.project.id);

    app.post(s.bulk_url())
        .acting_as(&s.user)
        .json(json!({ "ids": [s.issue, second, third], "status": "resolved" }))
        .await
        .assert_redirect();

    assert_eq!(laravel::cache::get::<i64>(&version_key).await?, Some(1));

    Ok(())
}

/// The assignee check runs inside the transaction and locks the membership row, so a removal of
/// the member cannot commit between the check and the assignment. SQLite has no row locks, so the
/// test checks the order of the queries. On Postgres, it also checks FOR UPDATE.
#[laravel::test]
async fn the_assignee_check_locks_the_membership_inside_the_transaction(app: Application) -> laravel::Result<()> {
    let s = setup(&app).await?;
    let colleague = member_of(&s.organization, Role::Member).await?;
    let change = IssueStateChange {
        status: None,
        in_release: None,
        in_next_release: false,
        muted_until: None,
        mute_end: None,
        changes_assignee: true,
        assignee_id: Some(colleague.id),
    };

    let log = Arc::new(Mutex::new(Vec::<String>::new()));
    let sink = Arc::clone(&log);
    db::listen(move |query| sink.lock().unwrap().push(query.sql.to_lowercase().replace('`', "\"")));

    issues::change_one(&s.project, s.issue, &s.user, &change).await?;

    let queries = log.lock().unwrap().clone();
    let transaction = queries
        .iter()
        .position(|sql| sql.starts_with("savepoint") || sql.starts_with("begin"))
        .unwrap_or_else(|| panic!("No transaction in {queries:#?}"));
    let membership = queries
        .iter()
        .enumerate()
        .skip(transaction)
        .position(|(_, sql)| sql.starts_with("select") && sql.contains("from \"organization_user\""))
        .map(|offset| offset + transaction)
        .unwrap_or_else(|| panic!("No membership read in the transaction: {queries:#?}"));
    let update = queries
        .iter()
        .position(|sql| sql.starts_with("update \"issues\""))
        .unwrap_or_else(|| panic!("No update in {queries:#?}"));
    assert!(membership < update, "{queries:#?}");

    if std::env::var("TEST_DATABASE_URL").is_ok_and(|url| url.starts_with("postgres")) {
        assert!(queries[membership].contains("for update"), "{}", queries[membership]);
    }

    assert_eq!(column::<UserId>(s.issue, "assigned_user_id").await, Some(colleague.id));

    Ok(())
}

/// The unmute job reads the due issues, then unmutes them. A user can resolve or mute an issue
/// again between the read and the write. The write must then keep the new state and write no
/// `unmuted` activity.
#[laravel::test]
async fn the_unmute_keeps_a_change_made_after_its_read(app: Application) -> laravel::Result<()> {
    let s = setup(&app).await?;
    let ended = Some(at("2026-12-11 09:00:00"));
    let muted = |title: &str| NewIssue {
        status: "muted",
        muted_until: ended,
        ..NewIssue::titled(title)
    };
    let resolved = create_issue(s.project.id, muted("Resolved after the read")).await?;
    let muted_again = create_issue(s.project.id, muted("Muted again after the read")).await?;
    let due = create_issue(s.project.id, muted("Still due")).await?;

    // The changes of a user after the read of the job.
    db::table("issues")
        .filter(col("id").eq(resolved))
        .update(values! { status: "resolved", muted_until: None::<String> })
        .await?;
    db::table("issues")
        .filter(col("id").eq(muted_again))
        .update(values! { muted_until: at("2026-12-12 10:00:00") })
        .await?;

    let pairs = [resolved, muted_again, due].map(|id| (id, s.project.id));
    let count = app::actions::unmute_issues::unmute_due(&pairs).await?;

    assert_eq!(count, 1);
    assert_eq!(status_of(resolved).await?, "resolved");
    assert_eq!(status_of(muted_again).await?, "muted");
    assert_eq!(status_of(due).await?, "unresolved");
    assert_eq!(activity_types(resolved).await?, [] as [String; 0]);
    assert_eq!(activity_types(muted_again).await?, [] as [String; 0]);
    assert_eq!(activity_types(due).await?, ["unmuted"]);

    Ok(())
}

#[laravel::test]
async fn the_comment_action_refuses_an_issue_of_another_project(app: Application) -> laravel::Result<()> {
    let s = setup(&app).await?;
    let (_, _, other_project) = workspace(Role::Owner).await?;
    let foreign = create_issue(other_project.id, NewIssue::default()).await?;

    let error = issues::comment(&s.project, foreign, &s.user, "A note")
        .await
        .expect_err("the issue is not in the project");

    assert_eq!(error.status(), 404);
    assert_eq!(db::table("issue_comments").count().await?, 0);
    assert_eq!(activity_types(foreign).await?, [] as [String; 0]);

    Ok(())
}
