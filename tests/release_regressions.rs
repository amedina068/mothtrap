//! The regression rules of a resolve in a release, from the dogfood report of 2026-12-15. A user
//! resolves the issue with the action of the dashboard, the API and MCP. Then the ingest gets
//! events of several releases.
//!
//! - "Resolve in release X": an event of a release older than X keeps the issue resolved. An
//!   event of X, or of a release first seen after X, reopens it.
//! - "Resolve in the next release": an event of the latest release at the resolve keeps the issue
//!   resolved. An event of a release first seen later reopens it.
//!
//! Each regression writes a `regressed` row in the activity of the issue.

mod ingest_support;

use app::actions::issues::{self, IssueStateChange};
use app::models::{IssueId, IssueStatus, OrganizationId, OrganizationUser, Project, ProjectId, Role, User};
use ingest_support::{TestApp, error_event, new_id, send_event};
use laravel::model::create;
use laravel::testing::prelude::*;
use serde_json::{Value, json};

fn released(release: &str) -> Value {
    let mut event = error_event(&new_id(), "KeyError", "refund", 10);
    event["release"] = json!(release);
    event
}

async fn send(app: &mut TestApp, release: &str) {
    send_event(app, &released(release)).await;
    app.process().await;
}

async fn owner() -> laravel::Result<User> {
    let owner = User::factory().create().await?;
    create!(OrganizationUser {
        organization_id: OrganizationId::new(1),
        user_id: owner.id,
        role: Role::Owner,
    })
    .await?;
    Ok(owner)
}

fn resolve_in(release: Option<&str>, next_release: bool) -> IssueStateChange {
    IssueStateChange {
        status: Some(IssueStatus::Resolved),
        in_release: release.map(str::to_owned),
        in_next_release: next_release,
        muted_until: None,
        mute_count: None,
        changes_assignee: false,
        assignee_id: None,
    }
}

async fn resolve(app: &TestApp, change: &IssueStateChange) -> laravel::Result<()> {
    let project = Project::find(ProjectId::new(1)).await?.expect("the seed project");
    let issue_id = IssueId::new(app.count("SELECT MIN(id) FROM issues").await);
    issues::change_one(&project, issue_id, &owner().await?, change).await?;
    Ok(())
}

async fn status(app: &TestApp) -> String {
    app.text("SELECT status FROM issues").await.expect("a status")
}

async fn regressions(app: &TestApp) -> i64 {
    app.count("SELECT COUNT(*) FROM issue_signals WHERE kind = 'regression'")
        .await
}

async fn regressed_releases() -> Vec<String> {
    let rows = laravel::db::query!("SELECT data FROM issue_activity WHERE type = 'regressed' ORDER BY id")
        .select_as::<Value>()
        .await
        .expect("the activity rows");
    rows.into_iter()
        .map(|data| data["release"].as_str().unwrap_or("none").to_owned())
        .collect()
}

#[laravel::test]
async fn an_event_of_an_older_release_keeps_an_issue_resolved_in_a_later_release(
    laravel: Application,
) -> laravel::Result<()> {
    let mut app = TestApp::new(&laravel).await;
    send(&mut app, "cc-1.0.1").await;

    // cc-1.0.2 has no event yet.
    resolve(&app, &resolve_in(Some("cc-1.0.2"), false)).await?;
    send(&mut app, "cc-1.0.1").await;

    assert_eq!(status(&app).await, "resolved");
    assert_eq!(regressions(&app).await, 0);
    assert_eq!(regressed_releases().await, [] as [String; 0]);

    // The first event of cc-1.0.2, the release with the fix: a regression.
    send(&mut app, "cc-1.0.2").await;

    assert_eq!(status(&app).await, "unresolved");
    assert_eq!(regressions(&app).await, 1);
    assert_eq!(regressed_releases().await, ["cc-1.0.2"]);

    Ok(())
}

#[laravel::test]
async fn an_event_of_the_fix_release_reopens_an_issue_resolved_in_that_release(
    laravel: Application,
) -> laravel::Result<()> {
    let mut app = TestApp::new(&laravel).await;
    send(&mut app, "cc-1.0.1").await;
    send(&mut app, "cc-1.0.2").await;

    resolve(&app, &resolve_in(Some("cc-1.0.2"), false)).await?;

    // An older release: no regression.
    send(&mut app, "cc-1.0.1").await;
    assert_eq!(status(&app).await, "resolved");

    // The release with the fix: a regression.
    send(&mut app, "cc-1.0.2").await;
    assert_eq!(status(&app).await, "unresolved");
    assert_eq!(regressions(&app).await, 1);
    assert_eq!(regressed_releases().await, ["cc-1.0.2"]);

    Ok(())
}

#[laravel::test]
async fn a_release_first_seen_after_the_fix_release_reopens_the_issue(laravel: Application) -> laravel::Result<()> {
    let mut app = TestApp::new(&laravel).await;
    send(&mut app, "cc-1.0.2").await;

    resolve(&app, &resolve_in(Some("cc-1.0.2"), false)).await?;

    // The version text sorts before cc-1.0.2, but the project saw it later.
    send(&mut app, "cc-1.0.10").await;
    assert_eq!(status(&app).await, "unresolved");
    assert_eq!(regressed_releases().await, ["cc-1.0.10"]);

    Ok(())
}

#[laravel::test]
async fn resolve_in_the_next_release_reopens_only_on_a_later_release(laravel: Application) -> laravel::Result<()> {
    let mut app = TestApp::new(&laravel).await;
    send(&mut app, "cc-1.0.0").await;

    resolve(&app, &resolve_in(None, true)).await?;
    assert_eq!(
        app.text("SELECT resolved_in_release FROM issues").await.as_deref(),
        Some("cc-1.0.0")
    );
    assert_eq!(
        app.count("SELECT CAST(resolved_in_next_release AS INTEGER) FROM issues")
            .await,
        1
    );

    // The current release: no regression.
    send(&mut app, "cc-1.0.0").await;
    assert_eq!(status(&app).await, "resolved");

    // A release first seen after the resolve: a regression.
    send(&mut app, "cc-1.0.1").await;
    assert_eq!(status(&app).await, "unresolved");
    assert_eq!(regressions(&app).await, 1);
    assert_eq!(regressed_releases().await, ["cc-1.0.1"]);

    Ok(())
}

#[laravel::test]
async fn a_new_resolve_in_a_release_replaces_a_resolve_in_the_next_release(
    laravel: Application,
) -> laravel::Result<()> {
    let mut app = TestApp::new(&laravel).await;
    send(&mut app, "cc-1.0.0").await;

    resolve(&app, &resolve_in(None, true)).await?;
    resolve(&app, &resolve_in(Some("cc-1.0.0"), false)).await?;

    assert_eq!(
        app.count("SELECT CAST(resolved_in_next_release AS INTEGER) FROM issues")
            .await,
        0
    );

    // Now cc-1.0.0 is the release with the fix: its event is a regression.
    send(&mut app, "cc-1.0.0").await;
    assert_eq!(status(&app).await, "unresolved");

    Ok(())
}
