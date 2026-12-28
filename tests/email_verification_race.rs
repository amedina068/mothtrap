//! A person opens an old verification link while another request changes the email. The link proves
//! the old address, so the new address must not count as verified.
//!
//! The test needs two connections, so each write commits. On Postgres it has its own schema in the
//! database of `TEST_DATABASE_URL`. On SQLite it has its own file.

use std::path::PathBuf;
use std::time::Duration;

use app::models::User;
use laravel::auth::VerificationEmail;
use laravel::db::{self, AssertSqlSafe, Driver};
use laravel::mail;
use laravel::testing::prelude::*;

const SCHEMA: &str = "mothtrap_email_verification";

fn folder() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(format!("target/testing/email-verification-{}", std::process::id()))
}

fn app_with_commits() -> Application {
    let app = app::testing::configure_without_refresh();

    if std::env::var("TEST_DATABASE_URL").is_ok_and(|url| url.starts_with("postgres")) {
        return app
            .with_config(|config, _| {
                let connections = &mut config.database.connections;
                if let Some(postgres) = connections.remove("pgsql") {
                    let postgres = postgres.initialize("SET search_path TO mothtrap_email_verification");
                    connections.insert("pgsql".to_owned(), postgres);
                }
            })
            .create();
    }

    let _ = std::fs::remove_dir_all(folder());
    std::fs::create_dir_all(folder()).expect("make the database folder");
    let url = format!("sqlite://{}?mode=rwc", folder().join("database.sqlite").display());

    app.with_env("DB_CONNECTION", "sqlite")
        .with_env("DATABASE_URL", url.as_str())
        .create()
}

async fn migrate(app: &Application) -> laravel::Result<()> {
    let connection = db::default_connection()?;

    if connection.driver() == Driver::Postgres {
        for statement in [
            format!("DROP SCHEMA IF EXISTS {SCHEMA} CASCADE"),
            format!("CREATE SCHEMA {SCHEMA}"),
        ] {
            connection.query(AssertSqlSafe(statement)).statement().await?;
        }
        let schema: Option<String> = connection
            .query("SELECT CAST(current_schema() AS TEXT)")
            .scalar()
            .await?;
        assert_eq!(
            schema.as_deref(),
            Some(SCHEMA),
            "the test must not write to another schema"
        );
    }

    app.command("migrate --force").await.assert_successful();

    Ok(())
}

#[laravel::test(app = app_with_commits)]
async fn an_old_link_does_not_verify_an_email_that_changes_now(app: Application) -> laravel::Result<()> {
    migrate(&app).await?;
    let user = User::factory().unverified().create().await?;
    let mail = mail::fake();
    app.post("/email/verification-notification").acting_as(&user).await;
    let url = mail.queued::<VerificationEmail>()[0].mailable().url.clone();
    let link = url.strip_prefix("http://localhost").unwrap_or(&url).to_owned();

    // The change of the email is not committed, so the link still sees the old address.
    let mut change = db::begin().await?;
    change
        .query("UPDATE users SET email = 'victim@example.com'")
        .statement()
        .await?;
    let open = async { app.get(&link).acting_as(&user).await };
    let commit = async {
        tokio::time::sleep(Duration::from_secs(1)).await;
        change.commit().await
    };
    let (answer, committed) = tokio::join!(open, commit);
    committed?;

    answer.assert_status(403);
    let found = User::find_or_fail(user.id).await?;
    assert_eq!(found.email, "victim@example.com");
    assert_eq!(found.email_verified_at, None);

    Ok(())
}
