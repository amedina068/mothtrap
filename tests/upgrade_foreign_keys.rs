//! `mothtrap migrate` runs with the foreign keys off, so an upgrade of SQLite does not check each
//! foreign key of the whole database, and one old row with no parent does not stop it. Each other
//! command keeps the foreign keys on.

use std::path::PathBuf;
use std::process::Command;

use laravel::config::database::Database;
use laravel::db::{self, Driver};
use laravel::testing::prelude::*;

/// A migration in a transaction, so the framework checks the foreign keys after it when they are on.
const MIGRATION: &str = "2026_12_23_000400_create_alert_rule_windows_table";

fn folder() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("target/testing")
        .join(format!("upgrade-foreign-keys-{}", std::process::id()))
}

fn database_url() -> String {
    format!("sqlite://{}?mode=rwc", folder().join("database.sqlite").display())
}

/// The application of the `migrate` command on a SQLite file.
fn migrate_app() -> Application {
    let _ = std::fs::remove_dir_all(folder());
    std::fs::create_dir_all(folder()).expect("make the database folder");

    let app = app::testing::configure_without_refresh()
        .with_env("DB_CONNECTION", "sqlite")
        .with_env("DATABASE_URL", database_url().as_str());

    app::for_command(app, Some("migrate")).create()
}

#[laravel::test(app = migrate_app)]
async fn an_upgrade_does_not_stop_at_an_old_row_with_no_parent(app: Application) -> laravel::Result<()> {
    app.command("migrate --force").await.assert_successful();

    // An old row with no parent, and one migration that did not run yet.
    db::query!("INSERT INTO organization_user (organization_id, user_id, role) VALUES (999, 999, 'member')")
        .statement()
        .await?;
    db::default_connection()?
        .schema()
        .drop_if_exists("alert_rule_windows")
        .await?;
    db::query!("DELETE FROM migrations WHERE migration = {MIGRATION}")
        .delete()
        .await?;

    // The binary, as the start script of the image and a user run it.
    let output = Command::new(env!("CARGO_BIN_EXE_mothtrap"))
        .args(["migrate", "--force", "--no-interaction"])
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .env("APP_ENV", "production")
        .env("APP_KEY", "base64:2fl+Ktvkfl+Fuz4Qp/A75G2RTiWVA/ZoKZvp6fiiM10=")
        .env("DB_CONNECTION", "sqlite")
        .env("DATABASE_URL", database_url())
        .output()?;

    assert!(
        output.status.success(),
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(
        db::default_connection()?
            .schema()
            .has_table("alert_rule_windows")
            .await?
    );

    let _ = std::fs::remove_dir_all(folder());

    Ok(())
}

/// The web server has no command. The workers and the other commands have one.
#[tokio::test]
async fn only_the_migrate_command_turns_the_foreign_keys_off() {
    for command in [
        None,
        Some("queue:work"),
        Some("schedule:work"),
        Some("alerts:dispatch"),
        Some("events:prune"),
        Some("migrate:fresh"),
        Some("migrate"),
    ] {
        let app = app::for_command(app::testing::configure_without_refresh(), command).create();
        let off = app.config().section::<Database>().connections["sqlite"]
            .init_sql
            .iter()
            .any(|sql| sql.as_str() == "PRAGMA foreign_keys = OFF");

        assert_eq!(off, command == Some("migrate"), "{command:?}");
    }
}

#[laravel::test]
async fn the_app_has_the_foreign_keys_on(_app: Application) -> laravel::Result<()> {
    if db::default_connection()?.driver() == Driver::Sqlite {
        let keys: Option<i64> = db::query!("PRAGMA foreign_keys").scalar().await?;
        assert_eq!(keys, Some(1));
    }

    Ok(())
}
