//! The groups that a person deleted, with and without "discard".

use app::actions::{discarded_groups, issues};
use app::models::{IssueId, OrganizationId, OrganizationUser, Project, ProjectId, Role, User};
use laravel::db;
use laravel::model::create;
use laravel::queue;
use laravel::testing::prelude::*;
use serde_json::Value;

use crate::ingest_support::*;
use crate::old_issues::{add_browser_key, old_issue, visitor_sends};

fn noise(count: usize) -> Vec<Value> {
    (0..count)
        .map(|_| error_event(&new_id(), "NoiseError", "poll", 12))
        .collect()
}

async fn send(app: &mut TestApp, events: &[Value]) {
    for events in events.chunks(100) {
        let answer = app.send(batch_request(INGEST_KEY, events)).await;
        assert_eq!(answer.json["accepted"], events.len());
    }
    app.process().await;
}

pub(crate) async fn owner() -> laravel::Result<(User, Project)> {
    let user = User::factory().create().await?;
    create!(OrganizationUser {
        organization_id: OrganizationId::new(1),
        user_id: user.id,
        role: Role::Owner,
    })
    .await?;
    let project = Project::find(ProjectId::new(1)).await?.expect("the project");

    Ok((user, project))
}

async fn issue_ids() -> Vec<IssueId> {
    db::query!("SELECT id FROM issues WHERE deleted_at IS NULL ORDER BY id")
        .select_as::<i64>()
        .await
        .unwrap()
        .into_iter()
        .map(IssueId::new)
        .collect()
}

#[laravel::test]
async fn an_event_after_a_delete_makes_a_new_issue(laravel: Application) -> laravel::Result<()> {
    // The purge job does not run, so the deleted issue is still in the table.
    let _queue = queue::fake();
    let mut app = TestApp::new(&laravel).await;
    let (user, project) = owner().await?;
    send(&mut app, &noise(3)).await;
    let first = issue_ids().await;
    issues::delete(&project, &first, &user, false).await?;

    send(&mut app, &noise(2)).await;
    let next = issue_ids().await;
    assert_eq!(next.len(), 1);
    assert_ne!(next, first);
    let id = next[0];
    assert_eq!(
        app.count(&format!("SELECT times_seen FROM issues WHERE id = {id}"))
            .await,
        2
    );
    assert_eq!(
        app.count("SELECT COUNT(*) FROM issue_signals WHERE kind = 'new_issue'")
            .await,
        2
    );

    Ok(())
}

#[laravel::test]
async fn the_events_of_a_discarded_group_count_and_are_not_stored(laravel: Application) -> laravel::Result<()> {
    let mut app = TestApp::new(&laravel).await;
    let (user, project) = owner().await?;
    send(&mut app, &noise(1)).await;
    issues::delete(&project, &issue_ids().await, &user, true).await?;
    assert_eq!(app.count("SELECT COUNT(*) FROM issues").await, 0);

    // More events than the limit of the issue: the door holds the last ones as one record.
    app.set_time("2026-12-11T10:05:00Z");
    send(&mut app, &noise(250)).await;
    send(&mut app, &[error_event(&new_id(), "OtherError", "other", 40)]).await;

    assert_eq!(app.count("SELECT events FROM discarded_groups").await, 250);
    assert_eq!(
        app.text("SELECT CAST(last_event_at AS VARCHAR(19)) FROM discarded_groups")
            .await
            .as_deref(),
        Some("2026-12-11 10:05:00")
    );
    for (table, rows) in [
        ("issues", 1),
        ("events", 1),
        ("issue_hourly_counts", 1),
        ("issue_sampled_counts", 0),
        // The new issue has a signal, and the discarded group has none.
        ("issue_signals", 1),
    ] {
        assert_eq!(
            app.count(&format!("SELECT COUNT(*) FROM {table}")).await,
            rows,
            "{table}"
        );
    }

    // An event that the SDK sends again counts one time.
    let again = noise(1);
    send(&mut app, &again).await;
    send(&mut app, &again).await;
    assert_eq!(app.count("SELECT events FROM discarded_groups").await, 251);

    // The stop works for the next event, with no reload of a cache.
    let group = app.count("SELECT id FROM discarded_groups").await;
    discarded_groups::stop(&project, group, &user).await?;
    send(&mut app, &noise(1)).await;
    assert_eq!(
        app.count("SELECT COUNT(*) FROM issues WHERE title LIKE 'NoiseError%'")
            .await,
        1
    );

    Ok(())
}

/// A discarded group also matches by the hash of all the frames. It matches nothing in another
/// project.
#[laravel::test]
async fn a_discard_matches_the_secondary_hash_and_only_its_project(laravel: Application) -> laravel::Result<()> {
    let mut app = TestApp::new(&laravel).await;
    let (user, project) = owner().await?;
    send(&mut app, &noise(1)).await;
    issues::delete(&project, &issue_ids().await, &user, true).await?;
    app.exec("UPDATE discarded_groups SET fingerprint = 'other'").await;

    send(&mut app, &noise(1)).await;
    assert_eq!(app.count("SELECT events FROM discarded_groups").await, 1);
    assert_eq!(app.count("SELECT COUNT(*) FROM issues").await, 0);

    app.send(batch_request(OTHER_PROJECT_KEY, &noise(1))).await;
    app.process().await;
    assert_eq!(app.count("SELECT COUNT(*) FROM issues WHERE project_id = 2").await, 1);

    Ok(())
}

/// The owner discarded the group before an upgrade, so it has the hashes of the old rules.
#[laravel::test]
async fn an_old_discarded_group_continues_and_a_visitor_cannot_take_it(laravel: Application) -> laravel::Result<()> {
    let app = TestApp::new(&laravel).await;
    add_browser_key(&app).await;
    let (user, project) = owner().await?;
    let event = noise(1).remove(0);
    let (mut app, id) = old_issue(app, &event).await;
    issues::delete(&project, &[IssueId::new(id)], &user, true).await?;

    let version = "SELECT grouping_version FROM discarded_groups";
    visitor_sends(&mut app, &event).await;
    assert_eq!(app.count(version).await, 1);

    send(&mut app, &noise(1)).await;
    assert_eq!(app.count(version).await, 2);
    assert_eq!(app.count("SELECT events FROM discarded_groups").await, 2);
    assert_eq!(app.count("SELECT COUNT(*) FROM issues").await, 0);

    Ok(())
}
