//! The upgrade of the alert rules for the Rollbar level `critical`. Until v0.3.1, the ingest stored
//! `critical` as `fatal`. v0.3.2 keeps `critical`, below `fatal`. The migration
//! `CRITICAL_MIGRATION` sets each rule with the minimum level `fatal` to `critical`, so the rule
//! fires for the same events as before.
//!
//! Each test deletes the row of the migration from the `migrations` table and runs `migrate`
//! again, as an upgrade from v0.3.2 does.

mod alerts_support;

use alerts_support::{channel, issue, rule, signal, workspace};
use app::jobs::send_alert_notification::SendAlertNotification;
use app::models::{AlertRule, IssueStatus, Level, Project, Role, SignalKind};
use laravel::model::update;
use laravel::testing::prelude::*;
use laravel::{db, queue};
use serde_json::json;

const CRITICAL_MIGRATION: &str = "2026_12_15_000200_change_fatal_min_level_to_critical_in_alert_rules_table";

/// The project with no rule.
async fn project() -> laravel::Result<(Project, app::models::Organization)> {
    let (_, project, organization) = workspace(Role::Owner).await?;
    AlertRule::query()
        .filter(AlertRule::project_id.eq(project.id))
        .delete()
        .await?;

    Ok((project, organization))
}

async fn rule_with_level(project: &Project, name: &str, min_level: Option<Level>) -> laravel::Result<AlertRule> {
    let mut rule = rule(project, name, SignalKind::NewIssue, &[]).await?;
    update!(rule { min_level }).await?;

    Ok(rule)
}

async fn run_the_migration_again(app: &Application) -> laravel::Result<()> {
    db::query!("DELETE FROM migrations WHERE migration = {CRITICAL_MIGRATION}")
        .delete()
        .await?;
    app.command("migrate --force").await.assert_successful();

    let ran = db::query!("SELECT COUNT(*) FROM migrations WHERE migration = {CRITICAL_MIGRATION}")
        .scalar::<i64>()
        .await?;
    assert_eq!(ran, Some(1), "the migration ran again");

    Ok(())
}

async fn min_level(rule: &AlertRule) -> Option<Level> {
    rule.fresh().await.unwrap().unwrap().min_level
}

#[laravel::test]
async fn the_migration_changes_only_the_fatal_rules_to_critical(app: Application) -> laravel::Result<()> {
    let (project, _) = project().await?;
    let fatal = rule_with_level(&project, "Fatal", Some(Level::Fatal)).await?;
    let mut fatal_threshold = rule(&project, "Fatal spike", SignalKind::Threshold, &[]).await?;
    update!(fatal_threshold {
        min_level: Some(Level::Fatal),
        threshold_count: Some(10),
        threshold_window_minutes: Some(5),
    })
    .await?;
    let others = [
        (
            rule_with_level(&project, "Critical", Some(Level::Critical)).await?,
            Some(Level::Critical),
        ),
        (
            rule_with_level(&project, "Error", Some(Level::Error)).await?,
            Some(Level::Error),
        ),
        (
            rule_with_level(&project, "Warning", Some(Level::Warning)).await?,
            Some(Level::Warning),
        ),
        (
            rule_with_level(&project, "Info", Some(Level::Info)).await?,
            Some(Level::Info),
        ),
        (
            rule_with_level(&project, "Debug", Some(Level::Debug)).await?,
            Some(Level::Debug),
        ),
        (rule_with_level(&project, "All levels", None).await?, None),
    ];

    run_the_migration_again(&app).await?;

    assert_eq!(min_level(&fatal).await, Some(Level::Critical));
    assert_eq!(min_level(&fatal_threshold).await, Some(Level::Critical));
    for (rule, expected) in &others {
        assert_eq!(
            min_level(rule).await,
            *expected,
            "the rule {} keeps its level",
            rule.name
        );
    }
    let fatal_rules = db::query!("SELECT COUNT(*) FROM alert_rules WHERE min_level = 'fatal'")
        .scalar::<i64>()
        .await?;
    assert_eq!(fatal_rules, Some(0));

    Ok(())
}

#[laravel::test]
async fn a_migrated_fatal_rule_fires_for_critical_and_fatal_events(app: Application) -> laravel::Result<()> {
    let queue = queue::fake();
    let (project, organization) = project().await?;
    let email = channel(
        &organization,
        "email",
        "Email",
        json!({ "address": "oncall@example.com" }),
    )
    .await?;
    let mut fatal_rule = rule(&project, "Fatal only", SignalKind::NewIssue, &[&email]).await?;
    update!(fatal_rule {
        min_level: Some(Level::Fatal),
    })
    .await?;

    // v0.3.2 before the migration: the rule does not fire for a `critical` issue.
    let before = issue(&project, "Critical before", Level::Critical, IssueStatus::Unresolved).await?;
    signal(&before, SignalKind::NewIssue, None, None, None).await?;
    app.command("alerts:dispatch").await.assert_successful();
    queue.assert_pushed_times::<SendAlertNotification>(0);

    run_the_migration_again(&app).await?;

    let critical = issue(&project, "Critical after", Level::Critical, IssueStatus::Unresolved).await?;
    let fatal = issue(&project, "Fatal after", Level::Fatal, IssueStatus::Unresolved).await?;
    let error = issue(&project, "Error after", Level::Error, IssueStatus::Unresolved).await?;
    for issue in [&critical, &fatal, &error] {
        signal(issue, SignalKind::NewIssue, None, None, None).await?;
    }
    app.command("alerts:dispatch").await.assert_successful();

    queue.assert_pushed_times::<SendAlertNotification>(2);
    for title in ["Critical after", "Fatal after"] {
        queue.assert_pushed_where::<SendAlertNotification>(|job| {
            job.message.issue.as_ref().is_some_and(|issue| issue.title == title)
        });
    }

    Ok(())
}
