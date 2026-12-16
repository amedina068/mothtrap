use laravel::db;
use laravel::testing::prelude::*;

/// The ingest waits until the `migrations` table has a row for this migration
/// (`EXPECTED_MIGRATION` in src/ingest/store/schema.rs).
const EXPECTED_MIGRATION: &str = "2026_12_15_000200_change_fatal_min_level_to_critical_in_alert_rules_table";

#[laravel::test]
async fn the_migrations_create_the_tables_of_the_ingest(_app: Application) -> laravel::Result<()> {
    let ran = db::query!("SELECT COUNT(*) FROM migrations WHERE migration = {EXPECTED_MIGRATION}")
        .scalar::<i64>()
        .await?;
    assert_eq!(ran, Some(1));

    for table in [
        "users",
        "organizations",
        "organization_user",
        "projects",
        "project_keys",
        "releases",
        "environments",
        "issues",
        "events",
        "event_tags",
        "issue_hourly_counts",
        "issue_signals",
        "alert_rules",
        "alert_rule_channel",
        "notification_channels",
        "issue_environments",
        "issue_releases",
        "personal_access_tokens",
        "organization_invitations",
    ] {
        assert!(
            db::default_connection()?.schema().has_table(table).await?,
            "the table {table} exists"
        );
    }

    assert!(
        !db::default_connection()?.schema().has_table("passkeys").await?,
        "the passkeys table is dropped"
    );

    Ok(())
}

#[laravel::test]
async fn the_index_names_match_the_php_schema(_app: Application) -> laravel::Result<()> {
    assert!(
        db::default_connection()?
            .schema()
            .has_unique("project_keys", "project_keys_public_key_unique")
            .await?
    );
    assert!(
        db::default_connection()?
            .schema()
            .has_index("project_keys", "project_keys_updated_at_index")
            .await?
    );
    assert!(
        db::default_connection()?
            .schema()
            .has_unique("issues", "issues_project_id_fingerprint_unique")
            .await?
    );
    assert!(
        db::default_connection()?
            .schema()
            .has_index("issue_hourly_counts", "issue_hourly_counts_project_id_hour_index")
            .await?
    );
    assert!(
        db::default_connection()?
            .schema()
            .has_index(
                "issue_environments",
                "issue_environments_project_id_environment_issue_id_index"
            )
            .await?
    );

    Ok(())
}

/// A delete of a user or of an alert rule sets these columns to null. Each one has an index, so
/// the delete does not read the whole table.
#[laravel::test]
async fn each_set_null_foreign_key_has_an_index(_app: Application) -> laravel::Result<()> {
    for (table, index) in [
        ("issues", "issues_assigned_user_id_index"),
        ("issue_activity", "issue_activity_user_id_index"),
        ("issue_comments", "issue_comments_user_id_index"),
        ("issue_signals", "issue_signals_alert_rule_id_index"),
        (
            "organization_invitations",
            "organization_invitations_invited_by_user_id_index",
        ),
    ] {
        assert!(
            db::default_connection()?.schema().has_index(table, index).await?,
            "{table} has no index {index}"
        );
    }

    Ok(())
}

/// `db:seed` creates no user, as in v0.2.0. Before, it created `test@example.com` with the
/// password `password`.
#[laravel::test]
async fn the_default_seeder_creates_no_user(app: Application) -> laravel::Result<()> {
    app.seed(app::seeders::database).await;

    assert_eq!(db::table("users").count().await?, 0);

    Ok(())
}
