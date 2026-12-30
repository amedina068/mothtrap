//! The delete of an issue, the discard of its group and the purge of its rows.

mod support;

use std::time::{Duration, Instant};

use app::actions::issues::{self, IssueStateChange, StateChangeInput};
use app::actions::purge_issues::Progress;
use app::actions::{create_project, discarded_groups, prune_events, purge_issues};
use app::alerts::message::AlertMessage;
use app::jobs::PurgeIssues;
use app::jobs::send_alert_notification::SendAlertNotification;
use app::models::{
    DiscardedGroup, Issue, IssueId, IssueStatus, NotificationChannel, Organization, Project, Role, User,
};
use app::services::api_tokens;
use laravel::cache;
use laravel::db::{self, col, values};
use laravel::model::create;
use laravel::queue::{self, QueueFake};
use laravel::testing::prelude::*;
use laravel::validation::Sometimes;
use serde_json::Value;
use support::*;

struct Setup {
    user: User,
    organization: Organization,
    project: Project,
    issue: IssueId,
    kept: IssueId,
}

/// Two issues with one event each. The first one has a row in each table that names an issue.
async fn setup(role: Role) -> laravel::Result<Setup> {
    let (user, organization, project) = workspace(role).await?;
    let issue = create_issue(project.id, NewIssue::titled("PaymentError: account 4111")).await?;
    let kept = create_issue(project.id, NewIssue::titled("KeptError: other")).await?;
    let now = app::support::utc::now();

    for id in [issue, kept] {
        create_event(id, fixture("laravel-queue-job")).await?;
        add_hourly_count(id, now, 3).await?;
    }
    issues::comment(&project, issue, &user, "The cause is the bank.").await?;
    let event: i64 = db::table("events")
        .filter(col("issue_id").eq(issue))
        .value("id")
        .await?
        .expect("the event");
    let rows = [
        (
            "issue_signals",
            values! { project_id: project.id, issue_id: issue, kind: "new_issue", created_at: now, attempts: 0 },
        ),
        (
            "event_tags",
            values! { event_id: event, project_id: project.id, issue_id: issue, key: "plan", value: "pro" },
        ),
        (
            "issue_clients",
            values! { project_id: project.id, issue_id: issue, key: "browser", value: "Chrome", last_seen_day: now },
        ),
        (
            "issue_terms",
            values! { project_id: project.id, issue_id: issue, kind: "user", value: "42", last_seen_day: now },
        ),
        (
            "issue_sampled_counts",
            values! { issue_id: issue, bucket: now, level: "error", environment: "", count: 7 },
        ),
    ];
    for (table, row) in rows {
        db::table(table).insert(row).await?;
    }

    Ok(Setup {
        user,
        organization,
        project,
        issue,
        kept,
    })
}

impl Setup {
    fn list(&self) -> String {
        format!("/projects/{}/issues", self.project.id)
    }

    fn page(&self) -> String {
        format!("{}/{}", self.list(), self.issue)
    }

    fn groups(&self) -> String {
        format!("/projects/{}/discarded-groups", self.project.id)
    }
}

/// A token that can read and delete the issues.
async fn token(user: &User) -> String {
    token_with(user, &["issues:delete"]).await
}

async fn token_with(user: &User, abilities: &[&str]) -> String {
    let abilities: Vec<String> = abilities.iter().map(|ability| (*ability).to_owned()).collect();

    api_tokens::create_token(user, "agent", &abilities, None)
        .await
        .expect("the database answers")
        .expect("the token request is valid")
        .plain_text
}

/// The rows of a table that name the issue.
async fn rows_of(table: &str, issue: IssueId) -> laravel::Result<u64> {
    db::table(table.to_owned())
        .filter(col("issue_id").eq(issue))
        .count()
        .await
}

const TABLES: [&str; 11] = [
    "events",
    "event_tags",
    "issue_hourly_counts",
    "issue_sampled_counts",
    "issue_environments",
    "issue_releases",
    "issue_clients",
    "issue_terms",
    "issue_signals",
    "issue_activity",
    "issue_comments",
];

#[laravel::test]
async fn a_delete_removes_the_issue_and_each_row_of_it(app: Application) -> laravel::Result<()> {
    let s = setup(Role::Admin).await?;
    for table in TABLES {
        assert!(
            rows_of(table, s.issue).await? > 0,
            "{table} has a row before the delete"
        );
    }

    // The test queue runs the job at once.
    app.delete(s.page())
        .acting_as(&s.user)
        .json(json!({}))
        .await
        .assert_redirect_to(s.list());

    for table in TABLES {
        assert_eq!(rows_of(table, s.issue).await?, 0, "{table}");
    }
    assert!(Issue::find(s.issue).await?.is_none());
    assert!(Issue::find(s.kept).await?.is_some());
    assert_eq!(rows_of("events", s.kept).await?, 1);
    assert_eq!(count("discarded_groups").await?, 0);

    Ok(())
}

#[laravel::test]
async fn a_deleted_issue_is_hidden_at_once_on_each_surface(app: Application) -> laravel::Result<()> {
    let queue = queue::fake();
    let s = setup(Role::Owner).await?;
    let token = token(&s.user).await;
    let event_id: laravel::str::Uuid = db::table("events")
        .filter(col("issue_id").eq(s.issue))
        .value("event_id")
        .await?
        .expect("the event");
    let api = format!("/api/v1/projects/{}", s.project.id);
    // The totals are in the cache before the delete.
    app.get(s.list()).acting_as(&s.user).await.assert_ok();

    app.delete(s.page())
        .acting_as(&s.user)
        .json(json!({}))
        .follow_redirects()
        .await
        .assert_inertia()
        .component("issues/Index")
        .flash("toast.message", "Issue deleted.");

    // The rows are still in the database: the job did not run.
    queue.assert_pushed_times::<PurgeIssues>(1);
    assert_eq!(rows_of("events", s.issue).await?, 1);

    app.get(s.page()).acting_as(&s.user).await.assert_not_found();
    for (action, body) in [
        ("status", json!({ "status": "resolved" })),
        ("comments", json!({ "body": "Late" })),
    ] {
        app.post(format!("{}/{action}", s.page()))
            .acting_as(&s.user)
            .json(body)
            .await
            .assert_not_found();
    }
    app.delete(s.page())
        .acting_as(&s.user)
        .json(json!({}))
        .await
        .assert_not_found();

    for status in ["unresolved", "all", "resolved", "muted"] {
        let body = app
            .get(format!("{api}/issues?status={status}"))
            .token(&token)
            .await
            .assert_ok()
            .json();
        let listed: Vec<&Value> = body["data"]
            .as_array()
            .unwrap()
            .iter()
            .map(|issue| &issue["id"])
            .collect();
        let expected = if matches!(status, "unresolved" | "all") {
            vec![json!(s.kept)]
        } else {
            vec![]
        };
        assert_eq!(listed, expected.iter().collect::<Vec<_>>(), "{status}");
    }

    // The last event of the project is the one of an issue that a person can open.
    db::table("issues")
        .filter(col("id").eq(s.issue))
        .update(values! { last_seen: "2031-01-01 00:00:00".parse::<laravel::time::civil::DateTime>()? })
        .await?;
    let reader = token_with(&s.user, &["projects:read"]).await;
    let health = app.get(format!("{api}/health")).token(&reader).await.assert_ok().json();
    let last = health["data"]["last_event_at"].as_str().expect("a time");
    assert!(!last.starts_with("2031"), "{last}");

    let short_id = app::services::short_ids::format(s.issue);
    for path in [
        format!("/api/v1/issues/{}", s.issue),
        format!("/api/v1/issues/{short_id}"),
        format!("/api/v1/issues/{}/events", s.issue),
        format!("/api/v1/issues/{}/comments", s.issue),
        format!("{api}/events/{event_id}"),
    ] {
        app.get(&path).token(&token).await.assert_status(404);
    }
    let found = app
        .get(format!("{api}/issues?status=all&query={short_id}"))
        .token(&token)
        .await
        .json();
    assert_eq!(found["data"], json!([]));

    // The counts.
    let counts = app::queries::issue_list::status_counts(s.project.id).await?;
    assert_eq!(counts, json!({ "unresolved": 1, "resolved": 0, "muted": 0 }));
    let stats = app::queries::project_stats::for_projects(vec![s.project.id]).await?;
    assert_eq!(stats[0].unresolved_count, 1);

    // The dispatcher sends nothing for it.
    let run = app.command("alerts:dispatch --json").await;
    let output: Value = serde_json::from_str(run.output()).expect("JSON");
    assert_eq!(output["data"]["notifications"], 0);

    Ok(())
}

#[laravel::test]
async fn only_an_admin_or_an_owner_deletes(app: Application) -> laravel::Result<()> {
    let s = setup(Role::Member).await?;
    let token = token(&s.user).await;
    let group = {
        let admin = member_of(&s.organization, Role::Admin).await?;
        issues::delete(&s.project, &[s.kept], &admin, true).await?;
        DiscardedGroup::query().first().await?.expect("the group").id
    };

    app.delete(s.page())
        .acting_as(&s.user)
        .json(json!({}))
        .await
        .assert_forbidden();
    app.delete(format!("{}/bulk", s.list()))
        .acting_as(&s.user)
        .json(json!({ "ids": [s.issue] }))
        .await
        .assert_forbidden();
    app.delete(format!("{}/{group}", s.groups()))
        .acting_as(&s.user)
        .json(json!({}))
        .await
        .assert_forbidden();
    for path in [
        format!("/api/v1/issues/{}", s.issue),
        format!("/api/v1/projects/{}/discarded-groups/{group}", s.project.id),
    ] {
        app.delete(&path).token(&token).await.assert_status(403);
    }

    // A member reads the list and has no right to change it.
    app.get(s.groups())
        .acting_as(&s.user)
        .await
        .assert_inertia()
        .component("projects/DiscardedGroups")
        .equals("can.manage", false)
        .equals("groups.data.0.title", "KeptError: other");

    assert!(Issue::find_live(s.issue).await?.is_some());
    assert_eq!(count("discarded_groups").await?, 1);

    // A user of another organization gets 404 on each route.
    let (stranger, _, _) = workspace(Role::Owner).await?;
    for path in [s.page(), format!("{}/{group}", s.groups())] {
        app.delete(&path)
            .acting_as(&stranger)
            .json(json!({}))
            .await
            .assert_not_found();
    }
    app.get(s.groups()).acting_as(&stranger).await.assert_not_found();

    Ok(())
}

/// An admin of two projects cannot stop a discard of one project with the URL of the other project.
#[laravel::test]
async fn a_discarded_group_of_another_project_answers_404(app: Application) -> laravel::Result<()> {
    let s = setup(Role::Owner).await?;
    let token = token(&s.user).await;
    issues::delete(&s.project, &[s.issue], &s.user, true).await?;
    let group = DiscardedGroup::query().first().await?.expect("the group").id;
    let sibling = create_project::create_project(&s.organization, "Sibling", None).await?;

    app.delete(format!("/projects/{}/discarded-groups/{group}", sibling.id))
        .acting_as(&s.user)
        .json(json!({}))
        .await
        .assert_not_found();
    app.delete(format!("/api/v1/projects/{}/discarded-groups/{group}", sibling.id))
        .token(&token)
        .await
        .assert_status(404);
    assert_eq!(DiscardedGroup::query().count().await?, 1);

    Ok(())
}

#[laravel::test]
async fn delete_and_discard_keeps_the_group_and_who_did_it(app: Application) -> laravel::Result<()> {
    let s = setup(Role::Owner).await?;
    let before = Issue::find(s.issue).await?.expect("the issue");

    app.delete(s.page())
        .acting_as(&s.user)
        .json(json!({ "discard": true }))
        .follow_redirects()
        .await
        .assert_inertia()
        .flash("toast.message", "Issue deleted. Mothtrap discards its next events.");

    let group = DiscardedGroup::query().first().await?.expect("the group");
    assert_eq!(group.fingerprint, before.fingerprint);
    assert_eq!(group.secondary_hash, before.secondary_hash);
    assert_eq!(group.title, before.title);
    assert_eq!(group.events, 0);

    app.get(s.groups())
        .acting_as(&s.user)
        .await
        .assert_inertia()
        .equals("can.manage", true)
        .equals("groups.data.0.id", group.id)
        .equals("groups.data.0.events", 0)
        .equals("groups.data.0.last_event_at", Value::Null)
        .equals("groups.data.0.discarded_by.name", s.user.name.as_str());

    // The issue list says how many errors it does not have.
    let id = group.id;
    db::query!("UPDATE discarded_groups SET events = 1204 WHERE id = {id}")
        .update()
        .await?;
    app.get(s.list())
        .acting_as(&s.user)
        .await
        .assert_inertia()
        .equals("discarded", json!({ "groups": 1, "events": 1204 }));

    // The user has no role in the other project. The stop removes the group.
    let other = other_project().await?;
    let error = discarded_groups::stop(&other, group.id, &s.user).await.unwrap_err();
    assert_eq!(error.status(), 403);
    app.delete(format!("{}/{}", s.groups(), group.id))
        .acting_as(&s.user)
        .from(&s.groups())
        .json(json!({}))
        .follow_redirects()
        .await
        .assert_inertia()
        .flash("toast.message", "Discard stopped. The next event makes a new issue.");
    assert_eq!(count("discarded_groups").await?, 0);
    app.get(s.list())
        .acting_as(&s.user)
        .await
        .assert_inertia()
        .equals("discarded", Value::Null);

    Ok(())
}

#[laravel::test]
async fn the_bulk_delete_takes_1_to_100_issues_of_the_project(app: Application) -> laravel::Result<()> {
    let s = setup(Role::Admin).await?;
    let other = other_project().await?;
    let foreign = create_issue(other.id, NewIssue::default()).await?;
    let url = format!("{}/bulk", s.list());

    for ids in [json!([]), json!((1..=101).collect::<Vec<i64>>()), json!("all")] {
        app.delete(&url)
            .acting_as(&s.user)
            .json(json!({ "ids": ids }))
            .await
            .assert_invalid(&["ids"]);
    }

    app.delete(&url)
        .acting_as(&s.user)
        .from(&s.list())
        .json(json!({ "ids": [s.issue, s.kept, foreign, s.issue], "discard": true }))
        .follow_redirects()
        .await
        .assert_inertia()
        .flash(
            "toast.message",
            "2 issues deleted. Mothtrap discards their next events. 1 other issue was already deleted.",
        );

    assert_eq!(count("issues").await?, 1);
    assert!(Issue::find_live(foreign).await?.is_some());
    assert_eq!(count("discarded_groups").await?, 2);

    Ok(())
}

/// The setup guide is for a project that never had an issue. A project with no issue left had one, with
/// and without a discard, and also after the purge.
#[laravel::test]
async fn a_project_with_no_issue_left_does_not_look_new(app: Application) -> laravel::Result<()> {
    let queue = queue::fake();
    let s = setup(Role::Admin).await?;
    let new = create_project::create_project(&s.organization, "New app", None).await?;
    let looks_new = async |project: &Project| -> laravel::Result<bool> {
        let page = app
            .get(format!("/projects/{}/issues", project.id))
            .acting_as(&s.user)
            .await
            .assert_inertia();
        Ok(page.prop("workspace.project.had_issue") != Some(&json!(true)))
    };
    assert!(looks_new(&new).await?);
    assert!(!looks_new(&s.project).await?);

    issues::delete(&s.project, &[s.issue, s.kept], &s.user, false).await?;
    assert!(!looks_new(&s.project).await?);

    purge_issues::purge(&newest_chain(&queue), 100, Duration::MAX).await?;
    assert_eq!(count("issues").await?, 0);
    assert!(!looks_new(&s.project).await?);

    // A delete that finds no issue does not change a new project.
    issues::delete(&new, &[s.issue], &s.user, true).await?;
    assert!(looks_new(&new).await?);

    Ok(())
}

/// The issue page sends the filters of the list that the user came from.
#[laravel::test]
async fn a_delete_goes_back_to_the_filtered_list(app: Application) -> laravel::Result<()> {
    let s = setup(Role::Admin).await?;
    let plain = s.list();
    let filtered = format!("{plain}?status=all&tag[]=plan:pro&page=2");
    for (list, target) in [
        (json!("status=all&tag[]=plan:pro&page=2"), &filtered),
        (json!(null), &plain),
        (json!(""), &plain),
        // A text that is not a query string changes nothing, and it does not stop the delete.
        (json!("a=1\r\nSet-Cookie: x=1"), &plain),
        (json!("a".repeat(5000)), &plain),
    ] {
        let issue = create_issue(s.project.id, NewIssue::default()).await?;
        app.delete(format!("{plain}/{issue}"))
            .acting_as(&s.user)
            .json(json!({ "list": list }))
            .await
            .assert_redirect_to(target);
        assert!(Issue::find_live(issue).await?.is_none());
    }

    // The history of the browser has the issue, so the next page clears it.
    app.delete(s.page())
        .acting_as(&s.user)
        .follow_redirects()
        .await
        .assert_see_html(r#""clearHistory":true"#);

    Ok(())
}

/// The rows of the browser can be old: another person deleted some of the issues, or all of them.
#[laravel::test]
async fn the_bulk_delete_says_which_issues_were_already_deleted(app: Application) -> laravel::Result<()> {
    let s = setup(Role::Admin).await?;
    let url = format!("{}/bulk", s.list());
    issues::delete(&s.project, &[s.issue], &s.user, false).await?;

    for (ids, kind, message) in [
        // An id that the browser sends two times is one issue.
        (
            json!([s.issue, s.kept, s.kept]),
            "success",
            "Issue deleted. Mothtrap discards its next events. 1 other issue was already deleted.",
        ),
        (
            json!([s.issue, s.kept]),
            "error",
            "Nothing changed. These issues were already deleted.",
        ),
        (
            json!([s.kept]),
            "error",
            "Nothing changed. This issue was already deleted.",
        ),
    ] {
        app.delete(&url)
            .acting_as(&s.user)
            .from(&s.list())
            .json(json!({ "ids": ids, "discard": true }))
            .follow_redirects()
            .await
            .assert_inertia()
            .flash("toast.type", kind)
            .flash("toast.message", message);
    }

    Ok(())
}

#[laravel::test]
async fn the_rest_api_deletes_discards_lists_and_stops(app: Application) -> laravel::Result<()> {
    let s = setup(Role::Admin).await?;
    let token = token(&s.user).await;
    let groups = format!("/api/v1/projects/{}/discarded-groups", s.project.id);

    // A value that is not a boolean deletes nothing.
    app.delete(format!("/api/v1/issues/{}?discard=yes", s.issue))
        .token(&token)
        .await
        .assert_status(422);
    assert!(Issue::find_live(s.issue).await?.is_some());

    app.delete(format!("/api/v1/issues/{}", s.kept))
        .token(&token)
        .await
        .assert_status(204);
    let list = app.get(&groups).token(&token).await.assert_ok().json();
    assert_eq!(list["data"], json!([]));

    app.delete(format!("/api/v1/issues/{}?discard=true", s.issue))
        .token(&token)
        .await
        .assert_status(204);
    let list = app.get(&groups).token(&token).await.assert_ok().json();
    assert_eq!(list["data"][0]["title"], "PaymentError: account 4111");
    assert_eq!(list["data"][0]["discarded_by"]["id"], json!(s.user.id));
    assert_eq!(list["meta"]["per_page"], 25);

    let group = &list["data"][0]["id"];
    for status in [204, 404] {
        app.delete(format!("{groups}/{group}"))
            .token(&token)
            .await
            .assert_status(status);
    }

    Ok(())
}

/// The text of an event can tell an agent to delete an issue. So the token of an agent, a token with no
/// list of abilities in the command, and each token of an old version with a list cannot do it.
#[laravel::test]
async fn a_delete_needs_the_ability_issues_delete(app: Application) -> laravel::Result<()> {
    let s = setup(Role::Owner).await?;
    let group = create_discarded_group(s.project.id, "Error: poll").await?;
    let paths = [
        format!("/api/v1/projects/{}/discarded-groups/{group}", s.project.id),
        format!("/api/v1/issues/{}", s.issue),
    ];
    let old_list = [
        "issues:read",
        "issues:write",
        "projects:read",
        "projects:write",
        "releases:read",
        "releases:write",
    ];
    let default = api_tokens::default_abilities();
    let default: Vec<&str> = default.iter().map(String::as_str).collect();

    for abilities in [&api_tokens::AGENT[..], &old_list, &default] {
        let token = token_with(&s.user, abilities).await;
        for path in &paths {
            let answer = app.delete(path).token(&token).await.assert_status(403).json();
            assert_eq!(answer["message"], "This token does not have the issues:delete ability.");
        }
    }
    assert!(Issue::find_live(s.issue).await?.is_some());
    assert_eq!(count("discarded_groups").await?, 1);

    // A `*` token has each product ability.
    let token = token(&s.user).await;
    db::table("personal_access_tokens")
        .filter(col("name").eq("agent"))
        .update(values! { abilities: r#"["*"]"# })
        .await?;
    for path in &paths {
        app.delete(path).token(&token).await.assert_status(204);
    }

    Ok(())
}

#[laravel::test]
async fn the_purge_works_in_steps_and_can_start_again(_app: Application) -> laravel::Result<()> {
    let queue = queue::fake();
    let s = setup(Role::Owner).await?;
    for _ in 0..4 {
        create_event(s.issue, fixture("laravel-queue-job")).await?;
    }

    // An issue that no person deleted keeps its rows.
    assert_eq!(purge_issues::purge("a", 2, Duration::MAX).await?, Progress::Done);
    assert_eq!(rows_of("events", s.issue).await?, 5);

    issues::delete(&s.project, &[s.issue], &s.user, false).await?;
    let chain = newest_chain(&queue);

    // Each run has no time, so it does one step. The first one deletes the hourly counts, and the next
    // ones delete 2 events.
    let mut left = Vec::new();
    while purge_issues::purge(&chain, 2, Duration::ZERO).await? == Progress::More {
        left.push(rows_of("events", s.issue).await?);
        assert_eq!(rows_of("issue_hourly_counts", s.issue).await?, 0);
        assert!(left.len() < 10, "the purge ends");
    }
    assert_eq!(left, [5, 3, 1, 0]);
    assert!(Issue::find(s.issue).await?.is_none());
    assert_eq!(rows_of("events", s.kept).await?, 1);

    Ok(())
}

#[laravel::test]
async fn the_daily_prune_starts_a_lost_purge_again(app: Application) -> laravel::Result<()> {
    let queue = queue::fake();
    let s = setup(Role::Owner).await?;
    issues::delete(&s.project, &[s.issue], &s.user, false).await?;
    queue.assert_pushed_times::<PurgeIssues>(1);

    prune_events::prune_events().await?;
    queue.assert_pushed_times::<PurgeIssues>(1);

    app.travel_to("2030-01-01T00:00:00Z".parse::<laravel::time::Timestamp>()?);
    prune_events::prune_events().await?;
    queue.assert_pushed_times::<PurgeIssues>(2);

    Ok(())
}

fn newest_chain(queue: &QueueFake) -> String {
    let jobs = queue.pushed::<PurgeIssues>();

    jobs.last().expect("a purge job").chain.clone()
}

/// Two persons delete at the same time, or one person deletes while a purge runs. The older chain stops
/// before its next step and queues nothing, so two runs never add up before an alert.
#[laravel::test]
async fn a_new_delete_replaces_the_chain_of_the_purge(_app: Application) -> laravel::Result<()> {
    let queue = queue::fake();
    let s = setup(Role::Owner).await?;
    issues::delete(&s.project, &[s.issue], &s.user, false).await?;
    let first = newest_chain(&queue);
    assert_eq!(purge_issues::purge(&first, 1, Duration::ZERO).await?, Progress::More);

    issues::delete(&s.project, &[s.kept], &s.user, false).await?;
    let second = newest_chain(&queue);
    assert_eq!(purge_issues::purge(&first, 1, Duration::MAX).await?, Progress::Replaced);
    PurgeIssues { chain: first.clone() }.handle().await?;
    assert_eq!((count("issues").await?, count("events").await?), (2, 2));
    queue.assert_pushed_times::<PurgeIssues>(2);

    // After a clear of the cache, only one of the two chains continues.
    cache::flush().await?;
    assert_eq!(purge_issues::purge(&second, 1, Duration::ZERO).await?, Progress::More);
    assert_eq!(
        purge_issues::purge(&first, 1, Duration::ZERO).await?,
        Progress::Replaced
    );

    // The newest chain purges the issues of the two deletes.
    PurgeIssues { chain: second }.handle().await?;
    assert_eq!((count("issues").await?, count("events").await?), (0, 0));
    queue.assert_pushed_times::<PurgeIssues>(2);

    Ok(())
}

fn database_queue_app() -> Application {
    app::testing::configure()
        .with_env("QUEUE_CONNECTION", "database")
        .create()
}

/// The jobs in the queue, in the order of the worker.
async fn waiting_jobs() -> laravel::Result<Vec<&'static str>> {
    let payloads = db::query!("SELECT payload FROM jobs ORDER BY id")
        .select_as::<String>()
        .await?;

    Ok(payloads
        .iter()
        .map(|payload| {
            if payload.contains("rustybar.alerts.send") {
                "alert"
            } else {
                "purge"
            }
        })
        .collect())
}

/// The worker runs one job at a time, so an alert waits for the jobs before it. A purge of 100 issues
/// takes many runs, and an alert waits for one of them only.
#[laravel::test(app = database_queue_app)]
async fn an_alert_waits_for_one_run_of_the_purge_after_a_delete_of_100_issues(app: Application) -> laravel::Result<()> {
    let s = setup(Role::Owner).await?;
    let mut ids = vec![s.issue];
    for _ in 1..100 {
        let issue = create_issue(s.project.id, NewIssue::default()).await?;
        create_event(issue, fixture("message-only")).await?;
        ids.push(issue);
    }
    let channel = create!(NotificationChannel {
        organization_id: s.organization.id,
        channel_type: "webhook",
        name: "Off",
        config: json!({ "url": "https://example.com/hook" }),
        is_active: false,
    })
    .await?;

    app.delete(format!("{}/bulk", s.list()))
        .acting_as(&s.user)
        .json(json!({ "ids": ids }))
        .await;
    let alert = SendAlertNotification {
        channel_id: channel.id,
        message: AlertMessage::test(&channel),
    };
    alert.dispatch().await?;
    assert_eq!(waiting_jobs().await?, ["purge", "alert"]);

    let start = Instant::now();
    app.command("queue:work --max-jobs=1 --stop-when-empty")
        .await
        .assert_successful();
    assert!(start.elapsed() < Duration::from_secs(8), "{:?}", start.elapsed());

    // The next run is behind the alert. Postgres is fast, and one run can delete all the issues.
    let jobs = waiting_jobs().await?;
    assert!(jobs == ["alert", "purge"] || jobs == ["alert"], "{jobs:?}");
    assert!(count("issues").await? < 101);
    app.command("queue:work --max-jobs=1 --stop-when-empty")
        .await
        .assert_successful();
    assert!(!waiting_jobs().await?.contains(&"alert"));

    Ok(())
}

/// A person can change an issue at the same time as another person deletes it.
#[laravel::test]
async fn a_change_of_a_deleted_issue_is_404(_app: Application) -> laravel::Result<()> {
    let _queue = queue::fake();
    let s = setup(Role::Owner).await?;
    issues::delete(&s.project, &[s.issue], &s.user, false).await?;
    let change = IssueStateChange::from_input(&StateChangeInput {
        status: Sometimes::Present(IssueStatus::Muted),
        in_release: None,
        in_next_release: Sometimes::Missing,
        muted_until: None,
        mute_condition: None,
        mute_count: None,
        assignee_id: Sometimes::Missing,
    })?;

    let error = issues::change_one(&s.project, s.issue, &s.user, &change)
        .await
        .unwrap_err();
    assert_eq!(error.status(), 404);
    assert_eq!(issues::change_many(&s.project, &[s.issue], &s.user, &change).await?, 0);
    assert_eq!(status_of(s.issue).await?, Issue::DELETED_STATUS);

    Ok(())
}
