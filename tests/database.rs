use app::actions::project_keys;
use laravel::db::{self, AssertSqlSafe};
use laravel::testing::prelude::*;

/// The ingest waits until the `migrations` table has a row for this migration
/// (`EXPECTED_MIGRATION` in src/ingest/store/schema.rs).
const EXPECTED_MIGRATION: &str = "2026_12_28_000100_create_issue_search_tables";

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
        "deploys",
        "source_maps",
        "issues",
        "events",
        "event_tags",
        "issue_hourly_counts",
        "issue_signals",
        "alert_rules",
        "alert_rule_channel",
        "alert_incidents",
        "alert_incident_closes",
        "alert_rule_issues",
        "notification_channels",
        "issue_environments",
        "issue_releases",
        "issue_clients",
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

/// The name of the migration that gives each project its Mothtrap keys.
const RUSTYBAR_KEYS_MIGRATION: &str = "2026_12_17_000100_add_rustybar_keys_to_projects";

/// Runs the Mothtrap keys migration one more time.
async fn run_mothtrap_keys_migration(app: &Application) -> laravel::Result<()> {
    rerun_migration(app, RUSTYBAR_KEYS_MIGRATION).await
}

/// The kind, the scope and the first 4 characters of each key of the project, by id.
async fn key_forms(project_id: i64) -> laravel::Result<Vec<(String, Option<String>, String)>> {
    #[derive(db::FromRow)]
    struct Row {
        kind: String,
        scope: Option<String>,
        public_key: String,
    }

    Ok(
        db::query!("SELECT kind, scope, public_key FROM project_keys WHERE project_id = {project_id} ORDER BY id")
            .select_as::<Row>()
            .await?
            .into_iter()
            .map(|row| (row.kind, row.scope, row.public_key[..4].to_owned()))
            .collect(),
    )
}

/// A key that the Mothtrap keys migration added.
#[derive(db::FromRow)]
struct AddedKey {
    name: String,
    #[db(rename = "public_key")]
    value: String,
    is_active: bool,
    rate_limit_per_minute: Option<i32>,
}

#[laravel::test]
async fn the_migration_gives_each_project_a_server_key_and_a_browser_key(app: Application) -> laravel::Result<()> {
    let at = "'2026-12-11 09:00:00'";

    // Project 1 has the legacy keys of v0.3. Project 2 has a server key and no browser key.
    // Project 3 has a delete in progress.
    for sql in [
        format!(
            "INSERT INTO organizations (id, name, slug, created_at, updated_at) VALUES (1, 'Acme', 'acme', {at}, {at})"
        ),
        format!(
            "INSERT INTO projects (id, organization_id, name, slug, created_at, updated_at) VALUES \
             (1, 1, 'Shop', 'shop', {at}, {at}), (2, 1, 'Api', 'api', {at}, {at})"
        ),
        format!(
            "INSERT INTO projects (id, organization_id, name, slug, deleted_at, created_at, updated_at) VALUES \
             (3, 1, 'Old', 'old', {at}, {at}, {at})"
        ),
        format!(
            "INSERT INTO project_keys (project_id, name, kind, public_key, scope, is_active, created_at, updated_at) VALUES \
             (1, 'Default', 'sentry', '0123456789abcdef0123456789abcdef', NULL, true, {at}, {at}), \
             (1, 'Server', 'rollbar', '1123456789abcdef0123456789abcdef', 'post_server_item', true, {at}, {at}), \
             (2, 'Mine', 'rustybar', 'rbs_2123456789abcdef0123456789abcdef', 'server', false, {at}, {at})"
        ),
    ] {
        db::default_connection()?.query(AssertSqlSafe(sql)).statement().await?;
    }

    run_mothtrap_keys_migration(&app).await?;

    let server = || ("rustybar".to_owned(), Some("server".to_owned()), "rbs_".to_owned());
    let browser = || ("rustybar".to_owned(), Some("browser".to_owned()), "rbp_".to_owned());
    let expected_shop = vec![
        ("sentry".to_owned(), None, "0123".to_owned()),
        (
            "rollbar".to_owned(),
            Some("post_server_item".to_owned()),
            "1123".to_owned(),
        ),
        server(),
        browser(),
    ];
    assert_eq!(key_forms(1).await?, expected_shop);
    // A disabled server key still counts, so project 2 gets only a browser key.
    assert_eq!(key_forms(2).await?, vec![server(), browser()]);
    assert_eq!(key_forms(3).await?, Vec::new());

    let added = db::query!(
        "SELECT name, public_key, is_active, rate_limit_per_minute FROM project_keys \
         WHERE project_id = 1 AND kind = 'rustybar' ORDER BY id"
    )
    .select_as::<AddedKey>()
    .await?;
    assert_eq!(
        added.iter().map(|key| key.name.as_str()).collect::<Vec<_>>(),
        ["Server key", "Browser key"]
    );
    for key in &added {
        assert!(key.is_active);
        assert_eq!(key.rate_limit_per_minute, None);
        assert_eq!(key.value.len(), 36);
        assert!(
            key.value[4..]
                .bytes()
                .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
        );
    }

    // A second run adds nothing and keeps the values.
    let before: Vec<String> = added.into_iter().map(|key| key.value).collect();
    run_mothtrap_keys_migration(&app).await?;
    assert_eq!(key_forms(1).await?, expected_shop);
    assert_eq!(key_forms(2).await?, vec![server(), browser()]);
    let after =
        db::query!("SELECT public_key FROM project_keys WHERE project_id = 1 AND kind = 'rustybar' ORDER BY id")
            .select_as::<String>()
            .await?;
    assert_eq!(after, before);

    Ok(())
}

/// The Mothtrap keys migrations add rows and change values only, so the ingest does not wait for
/// them.
#[test]
fn the_mothtrap_keys_migration_is_not_the_expected_migration_of_the_ingest() {
    assert_eq!(app::ingest::store::schema::EXPECTED_MIGRATION, EXPECTED_MIGRATION);
    assert_ne!(EXPECTED_MIGRATION, RUSTYBAR_KEYS_MIGRATION);
    assert_ne!(EXPECTED_MIGRATION, HASH_SERVER_KEYS_MIGRATION);
}

/// The name of the migration that hashes the Mothtrap server keys in clear text.
const HASH_SERVER_KEYS_MIGRATION: &str = "2026_12_17_000200_hash_rustybar_server_keys";

/// Each key of the project, by id: the kind, the scope and the stored value.
async fn stored_keys(project_id: i64) -> laravel::Result<Vec<(String, Option<String>, String)>> {
    #[derive(db::FromRow)]
    struct Row {
        kind: String,
        scope: Option<String>,
        #[db(rename = "public_key")]
        value: String,
    }

    Ok(
        db::query!("SELECT kind, scope, public_key FROM project_keys WHERE project_id = {project_id} ORDER BY id")
            .select_as::<Row>()
            .await?
            .into_iter()
            .map(|row| (row.kind, row.scope, row.value))
            .collect(),
    )
}

#[laravel::test]
async fn the_migration_replaces_each_server_key_in_clear_text_with_its_digest(app: Application) -> laravel::Result<()> {
    let at = "'2026-12-11 09:00:00'";
    // Test keys, not keys of an instance.
    let clear = "rbs_0123456789abcdef0123456789abcdef";
    let other = "rbs_fedcba9876543210fedcba9876543210";
    let hashed = project_keys::digest(other).expect("a server key").to_string();
    let browser = "rbp_00112233445566778899aabbccddeeff";
    let token = "1123456789abcdef0123456789abcdef";

    for sql in [
        format!(
            "INSERT INTO organizations (id, name, slug, created_at, updated_at) VALUES (1, 'Acme', 'acme', {at}, {at})"
        ),
        format!(
            "INSERT INTO projects (id, organization_id, name, slug, created_at, updated_at) VALUES \
             (1, 1, 'Shop', 'shop', {at}, {at})"
        ),
        format!(
            "INSERT INTO project_keys (project_id, name, kind, public_key, scope, is_active, created_at, updated_at) VALUES \
             (1, 'Server key', 'rustybar', '{clear}', 'server', true, {at}, {at}), \
             (1, 'New server key', 'rustybar', '{hashed}', 'server', true, {at}, {at}), \
             (1, 'Browser key', 'rustybar', '{browser}', 'browser', true, {at}, {at}), \
             (1, 'Server', 'rollbar', '{token}', 'post_server_item', true, {at}, {at})"
        ),
    ] {
        db::default_connection()?.query(AssertSqlSafe(sql)).statement().await?;
    }

    rerun_migration(&app, HASH_SERVER_KEYS_MIGRATION).await?;

    // The migration has its own copy of the digest. It gives the value of the app.
    let expected = vec![
        (
            "rustybar".to_owned(),
            Some("server".to_owned()),
            project_keys::digest(clear).expect("a server key").to_string(),
        ),
        ("rustybar".to_owned(), Some("server".to_owned()), hashed.clone()),
        ("rustybar".to_owned(), Some("browser".to_owned()), browser.to_owned()),
        (
            "rollbar".to_owned(),
            Some("post_server_item".to_owned()),
            token.to_owned(),
        ),
    ];
    assert_eq!(stored_keys(1).await?, expected);
    assert!(stored_keys(1).await?.iter().all(|(_, _, value)| value != clear));

    // A second run changes nothing.
    rerun_migration(&app, HASH_SERVER_KEYS_MIGRATION).await?;
    assert_eq!(stored_keys(1).await?, expected);

    Ok(())
}

/// Removes the row of the migration from `migrations`, then runs `migrate`.
async fn rerun_migration(app: &Application, name: &str) -> laravel::Result<()> {
    db::query!("DELETE FROM migrations WHERE migration = {name}")
        .delete()
        .await?;
    app.command_args(["migrate", "--force"]).await.assert_successful();

    let ran = db::query!("SELECT COUNT(*) FROM migrations WHERE migration = {name}")
        .scalar::<i64>()
        .await?;
    assert_eq!(ran, Some(1));

    Ok(())
}
