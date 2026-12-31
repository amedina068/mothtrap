//! The migration `2026_12_31_000100_clear_event_times_that_the_app_cannot_read`.

mod support;

use app::models::{Event, Role};
use laravel::db;
use laravel::testing::prelude::*;
use support::{add_release, create_event, issue, project_workspace};

const MIGRATION: &str = "2026_12_31_000100_clear_event_times_that_the_app_cannot_read";

#[laravel::test]
async fn an_old_event_with_a_time_after_the_limit_opens_again(app: Application) -> laravel::Result<()> {
    let (user, _, project) = project_workspace(Role::Owner).await?;
    let issue = issue(&project, "Far future", None).await?;
    let (far, _) = create_event(issue, json!({ "message": { "formatted": "x" } })).await?;
    let (last, _) = create_event(issue, json!({ "message": { "formatted": "x" } })).await?;
    db::query!("UPDATE events SET occurred_at = '9999-12-31 23:59:59' WHERE id = {far}")
        .update()
        .await?;
    db::query!("UPDATE events SET occurred_at = '9999-12-30 22:00:00' WHERE id = {last}")
        .update()
        .await?;
    assert!(Event::query().get().await.is_err());
    add_release(project.id, "1.0.0").await?;
    db::query!("UPDATE releases SET released_at = '9999-12-31 23:59:59'")
        .update()
        .await?;
    db::query!(
        "INSERT INTO deploys (project_id, release_id, client_id, environment, started_at, finished_at, deployed_at, created_at) \
         SELECT project_id, id, '0f8fad5b-d9cb-469f-a165-70867728950e', 'production', '9999-12-31 23:59:59', \
         '9999-12-31 23:59:59', '9999-12-31 23:59:59', '2026-12-31 10:00:00' FROM releases"
    )
    .insert()
    .await?;

    // The migration runs again, as in an upgrade of an instance that has such an event.
    db::query!("DELETE FROM migrations WHERE migration = {MIGRATION}")
        .delete()
        .await?;
    app.command("migrate --force").await.assert_successful();

    assert_eq!(Event::find_or_fail(far).await?.occurred_at, None);
    assert!(Event::find_or_fail(last).await?.occurred_at.is_some());
    let cleared = db::query!(
        "SELECT COUNT(*) FROM deploys d JOIN releases r ON r.id = d.release_id WHERE r.released_at IS NULL \
         AND d.started_at IS NULL AND d.finished_at IS NULL AND d.deployed_at = '2026-12-31 10:00:00'"
    )
    .scalar::<i64>()
    .await?;
    assert_eq!(cleared, Some(1));
    app.get(format!("/projects/{}/issues/{issue}", project.id))
        .acting_as(&user)
        .await
        .assert_ok();

    Ok(())
}
