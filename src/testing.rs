use std::sync::atomic::{AtomicUsize, Ordering};

use laravel::Application;
use laravel::foundation::ApplicationBuilder;

/// Create a fresh application for tests, reading `.env.testing` or `.env` with the overrides below.
pub fn create() -> Application {
    configure().create()
}

/// The test app runs on an in-memory SQLite database, so `cargo test` needs no server. Set
/// `TEST_DATABASE_URL` to run the same tests on Postgres, for example
/// `postgres://postgres:postgres@127.0.0.1:5432/mothtrap_test`.
pub fn configure() -> ApplicationBuilder {
    configure_without_refresh().refresh_database()
}

/// The test app with a mailer that sends email. The endpoint is a closed port of this computer, so
/// a test never reaches Amazon SES.
pub fn configure_with_mail() -> ApplicationBuilder {
    configure().with_envs([
        ("MAIL_MAILER", "ses"),
        ("AWS_DEFAULT_REGION", "us-east-1"),
        ("AWS_ACCESS_KEY_ID", "AKIDEXAMPLE"),
        ("AWS_SECRET_ACCESS_KEY", "secret-of-the-test"),
        ("AWS_ENDPOINT_URL_SESV2", "http://127.0.0.1:1"),
    ])
}

/// The test app with no `refresh_database`: each write commits. A test that needs commits, for
/// example a test of two connections on one SQLite file, sets `DATABASE_URL` and runs the
/// migrations itself.
pub fn configure_without_refresh() -> ApplicationBuilder {
    let database_url = database_url(std::env::var("TEST_DATABASE_URL").ok());
    let setup_nonce_file = setup_nonce_file();
    let source_map_dir = source_map_dir();
    let connection = if database_url.starts_with("postgres") {
        "pgsql"
    } else {
        "sqlite"
    };

    crate::configure().for_testing(env!("CARGO_MANIFEST_DIR")).with_envs([
        ("APP_ENV", "testing"),
        ("APP_DEBUG", "true"),
        ("APP_URL", "http://localhost"),
        ("APP_KEY", "base64:2fl+Ktvkfl+Fuz4Qp/A75G2RTiWVA/ZoKZvp6fiiM10="),
        ("BCRYPT_ROUNDS", "4"),
        ("BROADCAST_CONNECTION", "discard"),
        ("CACHE_STORE", "memory"),
        ("DB_CONNECTION", connection),
        ("DATABASE_URL", database_url.as_str()),
        ("FEATURE_STORE", "memory"),
        ("INERTIA_SSR", "false"),
        ("MAIL_MAILER", "log"),
        ("OTEL_SDK_DISABLED", "true"),
        ("QUEUE_CONNECTION", "sync"),
        ("MOTHTRAP_SETUP_NONCE_FILE", setup_nonce_file.as_str()),
        ("MOTHTRAP_SOURCE_MAP_DIR", source_map_dir.as_str()),
        ("SEARCH_ENGINE", "database"),
        ("SESSION_DRIVER", "memory"),
        ("SMS_SENDER", "log"),
        ("WORKFLOW_STORE", "memory"),
    ])
}

/// A new setup nonce file for each test app. A new setup token writes a new nonce, so with one
/// shared file a test could end the setup token of a test on another thread or in another process.
fn setup_nonce_file() -> String {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let number = NEXT.fetch_add(1, Ordering::Relaxed);

    format!(
        "{}/target/testing/setup_nonce-{}-{number}",
        env!("CARGO_MANIFEST_DIR"),
        std::process::id()
    )
}

/// A new source map folder for each test app. The project ids of the test databases repeat, so
/// a shared folder would mix the files of two tests, and the prune of one test would remove the
/// files of another test.
fn source_map_dir() -> String {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let number = NEXT.fetch_add(1, Ordering::Relaxed);

    format!(
        "{}/target/testing/source-maps-{}-{number}",
        env!("CARGO_MANIFEST_DIR"),
        std::process::id()
    )
}

/// The database of the test app. An unset or empty `TEST_DATABASE_URL` gives in-memory SQLite.
///
/// An empty value must not reach `DATABASE_URL`. The app then falls back to the SQLite file of
/// `DB_DATABASE`, and `refresh_database` lends numbered copies of that file to the tests. Laravel
/// for Rust 0.3.0 gives a copy to the next test before the SQLite connection of the last test
/// rolls back. The next test then fails at boot with "database is locked". In-memory SQLite gives
/// each test a database of its own, so no test waits for the connection of another test.
fn database_url(value: Option<String>) -> String {
    value
        .filter(|url| !url.trim().is_empty())
        .unwrap_or_else(|| "sqlite::memory:".to_owned())
}

#[cfg(test)]
mod tests {
    use super::database_url;

    #[test]
    fn an_unset_or_empty_url_gives_in_memory_sqlite() {
        assert_eq!(database_url(None), "sqlite::memory:");
        assert_eq!(database_url(Some(String::new())), "sqlite::memory:");
        assert_eq!(database_url(Some("  ".to_owned())), "sqlite::memory:");
    }

    #[test]
    fn a_url_is_kept() {
        let url = "postgres://postgres:postgres@127.0.0.1:5432/mothtrap_test";

        assert_eq!(database_url(Some(url.to_owned())), url);
    }
}
