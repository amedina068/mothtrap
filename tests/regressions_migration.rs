//! The migration `2026_12_24_000300_add_regressions_rules` on a database of v0.10.0 with many
//! projects.
//!
//! The test app has no `refresh_database`, so each statement commits, as in production. On SQLite,
//! the test makes its own file. On Postgres, it makes its own schema in the test database.

use std::path::PathBuf;

use app::models::Organization;
use laravel::db::{self, AssertSqlSafe};
use laravel::model::create;
use laravel::testing::prelude::*;

const MIGRATION: &str = "2026_12_24_000300_add_regressions_rules";

/// More projects than a server has, so a slow statement shows.
const UNCHANGED: i64 = 3000;

fn postgres_url() -> Option<String> {
    std::env::var("TEST_DATABASE_URL")
        .ok()
        .filter(|url| url.starts_with("postgres"))
}

fn folder() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("target/testing")
        .join(format!("regressions-migration-{}", std::process::id()))
}

fn schema() -> String {
    format!("regressions_migration_{}", std::process::id())
}

fn old_database_app() -> Application {
    if let Some(url) = postgres_url() {
        let separator = if url.contains('?') { '&' } else { '?' };
        let url = format!("{url}{separator}options=-c%20search_path%3D{}", schema());

        return app::testing::configure_without_refresh()
            .with_env("DATABASE_URL", url.as_str())
            .create();
    }

    let _ = std::fs::remove_dir_all(folder());
    std::fs::create_dir_all(folder()).expect("make the database folder");
    let url = format!("sqlite://{}?mode=rwc", folder().join("database.sqlite").display());

    app::testing::configure_without_refresh()
        .with_env("DB_CONNECTION", "sqlite")
        .with_env("DATABASE_URL", url.as_str())
        .create()
}

async fn run(sql: String) -> laravel::Result<()> {
    db::default_connection()?.query(AssertSqlSafe(sql)).statement().await?;

    Ok(())
}

/// A project with its rules in SQL, as v0.10.0 wrote them. `rules` is the name, the trigger and the
/// other values of each rule: `cooldown_minutes, is_active, environment, min_level`.
async fn project(organization: i64, id: i64, deleted: bool, rules: &[(&str, &str, &str)]) -> laravel::Result<()> {
    let deleted_at = if deleted { "'2026-12-24 10:00:00'" } else { "NULL" };
    run(format!(
        "INSERT INTO projects (id, organization_id, name, slug, deleted_at) \
         VALUES ({id}, {organization}, 'P{id}', 'p{id}', {deleted_at})"
    ))
    .await?;
    for (name, trigger, values) in rules {
        run(format!(
            "INSERT INTO alert_rules (project_id, name, \"trigger\", cooldown_minutes, is_active, environment, min_level) \
             VALUES ({id}, '{name}', '{trigger}', {values})"
        ))
        .await?;
    }

    Ok(())
}

/// The names of the rules for regressions of a project, each with the count of its channels.
async fn regressions(project: i64) -> laravel::Result<Vec<(String, i64)>> {
    db::query!(
        "SELECT r.name, (SELECT COUNT(*) FROM alert_rule_channel l WHERE l.alert_rule_id = r.id) \
         FROM alert_rules r WHERE r.project_id = {project} AND r.\"trigger\" = 'regression' ORDER BY r.id"
    )
    .select_as::<(String, i64)>()
    .await
}

async fn count(sql: &'static str) -> laravel::Result<i64> {
    Ok(db::default_connection()?
        .query(sql)
        .scalar::<i64>()
        .await?
        .unwrap_or_default())
}

#[laravel::test(app = old_database_app)]
async fn only_a_project_with_the_unchanged_default_rule_gets_the_new_rule(app: Application) -> laravel::Result<()> {
    if postgres_url().is_some() {
        run(format!("CREATE SCHEMA IF NOT EXISTS {}", schema())).await?;
        let current: Option<String> = db::query!("SELECT current_schema()::text").scalar().await?;
        assert_eq!(current, Some(schema()));
    }
    app.command("migrate --force").await.assert_successful();
    db::query!("DELETE FROM migrations WHERE migration = {MIGRATION}")
        .delete()
        .await?;

    let organization = create!(Organization {
        name: "Acme",
        slug: "acme",
    })
    .await?
    .id
    .get();
    let default = ("New issues", "new_issue", "60, true, NULL, NULL");

    run(format!(
        "INSERT INTO projects (id, organization_id, name, slug) \
         WITH RECURSIVE n(id) AS (SELECT 1 UNION ALL SELECT id + 1 FROM n WHERE id < {UNCHANGED}) \
         SELECT id, {organization}, 'P' || id, 'p' || id FROM n"
    ))
    .await?;
    run(
        "INSERT INTO alert_rules (project_id, name, \"trigger\", cooldown_minutes) \
         SELECT id, 'New issues', 'new_issue', 60 FROM projects"
            .to_owned(),
    )
    .await?;
    for channel in [1, 2] {
        run(format!(
            "INSERT INTO notification_channels (id, organization_id, type, name, config) \
             VALUES ({channel}, {organization}, 'slack', 'C{channel}', 'x')"
        ))
        .await?;
    }
    // The odd projects send to two channels.
    run(
        "INSERT INTO alert_rule_channel (alert_rule_id, notification_channel_id) \
         SELECT r.id, c.id FROM alert_rules r CROSS JOIN notification_channels c WHERE r.project_id % 2 = 1"
            .to_owned(),
    )
    .await?;

    // A person changed one value of the rule, removed it, or made a rule for regressions.
    let changed = [
        ("Errors", "new_issue", "60, true, NULL, NULL"),
        ("New issues", "threshold", "60, true, NULL, NULL"),
        ("New issues", "new_issue", "30, true, NULL, NULL"),
        ("New issues", "new_issue", "60, false, NULL, NULL"),
        ("New issues", "new_issue", "60, true, 'production', NULL"),
        ("New issues", "new_issue", "60, true, NULL, 'error'"),
    ];
    let mut id = 10_000;
    for rule in changed {
        id += 1;
        project(organization, id, false, &[rule]).await?;
    }
    let (no_rule, deleted, own_rule, twice) = (10_100, 10_101, 10_102, 10_103);
    project(organization, no_rule, false, &[]).await?;
    project(organization, deleted, true, &[default]).await?;
    project(
        organization,
        own_rule,
        false,
        &[default, ("Back again", "regression", "60, false, NULL, NULL")],
    )
    .await?;
    project(organization, twice, false, &[default, default]).await?;
    run(format!(
        "INSERT INTO alert_rule_channel (alert_rule_id, notification_channel_id) \
         SELECT id, 1 FROM alert_rules WHERE project_id IN ({own_rule}, {twice}) AND name = 'New issues'"
    ))
    .await?;
    let old_links = count("SELECT COUNT(*) FROM alert_rule_channel").await?;

    // The second run finds the row of the first in `migrations`, so it changes nothing.
    for _ in 0..2 {
        app.command("migrate --force").await.assert_successful();

        assert_eq!(regressions(1).await?, [("Regressions".to_owned(), 2)]);
        assert_eq!(regressions(2).await?, [("Regressions".to_owned(), 0)]);
        assert_eq!(regressions(twice).await?, [("Regressions".to_owned(), 1)]);
        assert_eq!(regressions(own_rule).await?, [("Back again".to_owned(), 0)]);
        for project in (10_001..=id).chain([no_rule, deleted]) {
            assert_eq!(regressions(project).await?, [], "project {project}");
        }
        assert_eq!(
            count("SELECT COUNT(*) FROM alert_rules WHERE name = 'Regressions'").await?,
            UNCHANGED + 1
        );
        assert_eq!(
            count("SELECT COUNT(*) FROM alert_rule_channel").await?,
            old_links + UNCHANGED + 1
        );
    }

    // The app reads the new rows.
    let rule = app::models::AlertRule::query()
        .filter(app::models::AlertRule::name.eq("Regressions"))
        .first()
        .await?
        .expect("a new rule");
    assert!(rule.is_active && rule.created_at.is_some() && rule.updated_at.is_some());
    assert_eq!(rule.cooldown_minutes, 60);

    if postgres_url().is_some() {
        run(format!("DROP SCHEMA {} CASCADE", schema())).await?;
    } else {
        let _ = std::fs::remove_dir_all(folder());
    }

    Ok(())
}
