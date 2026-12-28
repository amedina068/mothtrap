//! The delete of a project. Ports `ProjectPagesTest::test_delete_the_project_with_its_events` of
//! the PHP app. The PHP app deleted all rows in the request. The port hides the project and
//! deletes the rows in batches in the `PurgeProject` job.

mod support;

use app::actions::create_project::create_project;
use app::actions::delete_project::{self, Progress};
use app::jobs::{PurgeProject, ResolveIncident};
use app::models::{KeyKind, KeyScope, Project, Role};
use laravel::db::{self, Driver, col};
use laravel::model::create;
use laravel::queue;
use laravel::testing::prelude::*;
use std::time::{Duration, Instant};
use support::{count, event, issue, key, open_incident, project_workspace, utc};

/// Two issues with two events each, and two keys.
async fn project_with_events(project: &Project) -> laravel::Result<()> {
    key(project, "Default", KeyKind::Sentry, None).await?;
    key(project, "Server", KeyKind::Rollbar, Some(KeyScope::PostServerItem)).await?;

    for title in ["TypeError", "RuntimeException"] {
        let issue_id = issue(project, title, Some("1.0.0")).await?;
        event(project, issue_id, Some("1.0.0"), utc(2026, 12, 10, 10)).await?;
        event(project, issue_id, None, utc(2026, 12, 11, 10)).await?;
        let project_id = project.id;
        db::query!(
            "INSERT INTO issue_clients (project_id, issue_id, key, value, last_seen_day) \
             VALUES ({project_id}, {issue_id}, 'browser', 'Chrome', '2026-12-11 00:00:00')"
        )
        .insert()
        .await?;
    }

    Ok(())
}

/// The database deletes the pairs with the issue.
#[laravel::test]
async fn the_delete_of_an_issue_deletes_its_browsers(_app: Application) -> laravel::Result<()> {
    let (_, _, project) = project_workspace(Role::Owner).await?;
    project_with_events(&project).await?;
    let first: i64 = db::query!("SELECT MIN(id) FROM issues")
        .scalar()
        .await?
        .expect("an issue");
    assert_eq!(count("issue_clients").await?, 2);

    db::table("issues").filter(col("id").eq(first)).delete().await?;

    assert_eq!(count("issue_clients").await?, 1);

    Ok(())
}

#[laravel::test]
async fn delete_the_project_with_its_events(app: Application) -> laravel::Result<()> {
    let (user, organization, project) = project_workspace(Role::Owner).await?;
    project_with_events(&project).await?;
    let kept = create!(Project::factory() {
        organization_id: organization.id,
        name: "Kept",
        slug: "kept",
    })
    .await?;
    let kept_issue = issue(&kept, "Kept issue", None).await?;
    event(&kept, kept_issue, None, utc(2026, 12, 11, 10)).await?;
    let url = format!("/projects/{}", project.id);

    app.delete(&url)
        .acting_as(&user)
        .from(&url)
        .form([("confirm_name", "wrong")])
        .await
        .assert_invalid_messages(&[("confirm_name", "Type the project name to delete the project.")]);
    assert!(Project::find(project.id).await?.is_some());

    app.delete(&url)
        .acting_as(&user)
        .from(&url)
        .form([("confirm_name", "Checkout")])
        .await
        .assert_redirect_to("/projects");

    // The test queue runs the job at once.
    assert!(Project::find(project.id).await?.is_none());
    assert_eq!(count("events").await?, 1);
    assert_eq!(count("event_tags").await?, 1);
    assert_eq!(count("issue_clients").await?, 0);
    assert_eq!(count("issues").await?, 1);
    assert_eq!(count("project_keys").await?, 0);
    assert!(Project::find(kept.id).await?.is_some());

    Ok(())
}

#[laravel::test]
async fn the_delete_hides_the_project_at_once_and_queues_the_purge(app: Application) -> laravel::Result<()> {
    let queue = queue::fake();
    let (user, _, project) = project_workspace(Role::Admin).await?;
    project_with_events(&project).await?;

    app.delete(format!("/projects/{}", project.id))
        .acting_as(&user)
        .form([("confirm_name", "Checkout")])
        .follow_redirects()
        .await
        .assert_inertia()
        .component("projects/Index")
        .flash(
            "toast",
            json!({ "type": "success", "message": "Project Checkout deleted." }),
        )
        .equals("projects", json!([]))
        .equals("workspace.projects", json!([]));

    queue.assert_pushed_times::<PurgeProject>(1);
    queue.assert_pushed_where::<PurgeProject>(|job| job.project_id == project.id);

    // The keys go in the request, so the ingest refuses new events within 5 seconds.
    let hidden = Project::find(project.id)
        .await?
        .expect("the row stays until the job runs");
    assert!(hidden.deleted_at.is_some());
    assert_eq!(count("project_keys").await?, 0);
    assert_eq!(count("events").await?, 4);

    for path in ["", "/first-event", "/releases", "/keys", "/settings"] {
        app.get(format!("/projects/{}{path}", project.id))
            .acting_as(&user)
            .await
            .assert_not_found();
    }

    Ok(())
}

#[laravel::test]
async fn the_purge_deletes_the_rows_in_batches(_app: Application) -> laravel::Result<()> {
    let (_, _, project) = project_workspace(Role::Owner).await?;
    project_with_events(&project).await?;

    // Two events a batch and three batches a run. The first run deletes the 4 events with their
    // tags, then finds no more, so it has no batch left for the issues.
    assert_eq!(delete_project::purge_rows(project.id, 2, 3).await?, Progress::More);
    assert_eq!(count("events").await?, 0);
    assert_eq!(count("event_tags").await?, 0);
    assert_eq!(count("issues").await?, 2);

    let mut runs = 0;
    while delete_project::purge_rows(project.id, 2, 3).await? == Progress::More {
        runs += 1;
        assert!(runs < 10, "the purge ends");
    }

    assert_eq!(count("issues").await?, 0);
    assert!(Project::find(project.id).await?.is_none());

    // A second job for a project that is gone does nothing.
    assert_eq!(delete_project::purge_rows(project.id, 2, 3).await?, Progress::Done);

    Ok(())
}

#[laravel::test]
async fn the_purge_deletes_the_search_rows_of_a_large_issue_in_steps(_app: Application) -> laravel::Result<()> {
    let (_, _, project) = project_workspace(Role::Owner).await?;
    project_with_events(&project).await?;
    let project_id = project.id;
    db::query!(
        "INSERT INTO issue_terms (project_id, issue_id, kind, value, last_seen_day) \
         WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < 22000) \
         SELECT {project_id}, (SELECT MIN(id) FROM issues), 'user', 'u' || i, CURRENT_TIMESTAMP FROM n"
    )
    .statement()
    .await?;

    // Two batches delete the events, and the third one the first 5,000 rows of the search.
    let start = Instant::now();
    assert_eq!(delete_project::purge_rows(project.id, 4, 3).await?, Progress::More);
    assert_eq!(count("issue_terms").await?, 17000);
    assert_eq!(count("issues").await?, 2);

    while delete_project::purge_rows(project.id, 4, 3).await? == Progress::More {}

    assert_eq!(count("issue_terms").await?, 0);
    // A pause follows each of the 4 full steps, so the ingest can write. SQLite waits 100 ms or more.
    if db::default_connection()?.driver() == Driver::Sqlite {
        assert!(start.elapsed() >= Duration::from_millis(400), "{:?}", start.elapsed());
    }

    Ok(())
}

#[laravel::test]
async fn a_member_cannot_delete_a_project(app: Application) -> laravel::Result<()> {
    let (user, _, project) = project_workspace(Role::Member).await?;

    app.delete(format!("/projects/{}", project.id))
        .acting_as(&user)
        .form([("confirm_name", "Checkout")])
        .await
        .assert_forbidden();

    let other = support::other_project().await?;
    app.delete(format!("/projects/{}", other.id))
        .acting_as(&user)
        .form([("confirm_name", "Elsewhere")])
        .await
        .assert_not_found();

    assert_eq!(count("projects").await?, 2);

    Ok(())
}

/// The delete writes `deleted_at` and `updated_at` in the UTC format of the ingest
/// (`YYYY-MM-DD HH:MM:SS`), as each other time of the app. On Postgres the columns are
/// timestamps, so only SQLite stores the text.
#[laravel::test]
async fn the_delete_writes_the_times_in_the_utc_format(app: Application) -> laravel::Result<()> {
    app.travel_to("2026-12-11T10:00:00.250Z".parse::<laravel::time::Timestamp>()?);
    // The purge job would delete the row at once on the sync queue.
    let _queue = queue::fake();
    let (_, _, project) = project_workspace(Role::Owner).await?;

    delete_project::start_delete(&project).await?;

    if std::env::var("TEST_DATABASE_URL").is_ok_and(|url| url.starts_with("postgres")) {
        return Ok(());
    }

    let id = project.id;
    let times: Option<(String, String)> =
        laravel::db::query!("SELECT deleted_at, updated_at FROM projects WHERE id = {id}")
            .select_one_as()
            .await?;
    let expected = "2026-12-11 10:00:00".to_owned();
    assert_eq!(times, Some((expected.clone(), expected)));

    Ok(())
}

/// No person can resolve an issue of a deleted project in Mothtrap.
#[laravel::test]
async fn the_delete_closes_the_pagerduty_incidents_of_the_project(app: Application) -> laravel::Result<()> {
    let queue = queue::fake();
    let (user, organization, project) = project_workspace(Role::Admin).await?;
    let key = open_incident(&organization, issue(&project, "Boom", None).await?).await?;
    let kept = create_project(&organization, "Kept", None).await?;
    open_incident(&organization, issue(&kept, "Kept", None).await?).await?;

    app.delete(format!("/projects/{}", project.id))
        .acting_as(&user)
        .form([("confirm_name", "Checkout")])
        .await
        .assert_redirect();

    queue.assert_pushed_times::<ResolveIncident>(1);
    queue.assert_pushed_where::<ResolveIncident>(move |job| job.dedup_key == key);
    assert_eq!(count("alert_incidents").await?, 1);

    Ok(())
}
