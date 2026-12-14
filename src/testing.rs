use laravel::Application;
use laravel::foundation::ApplicationBuilder;

/// Create a fresh application for tests, reading `.env.testing` or `.env` with the overrides below.
pub fn create() -> Application {
    configure().create()
}

/// The test app runs on an in-memory SQLite database, so `cargo test` needs no server. Set
/// `TEST_DATABASE_URL` to run the same tests on Postgres, for example
/// `postgres://postgres:postgres@127.0.0.1:5432/rustybar_test`.
pub fn configure() -> ApplicationBuilder {
    let database_url = std::env::var("TEST_DATABASE_URL").unwrap_or_else(|_| "sqlite::memory:".to_owned());
    let connection = if database_url.starts_with("postgres") {
        "pgsql"
    } else {
        "sqlite"
    };

    crate::configure()
        .for_testing(env!("CARGO_MANIFEST_DIR"))
        .with_envs([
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
            (
                "RUSTYBAR_SETUP_NONCE_FILE",
                concat!(env!("CARGO_MANIFEST_DIR"), "/target/testing/setup_nonce"),
            ),
            ("SEARCH_ENGINE", "database"),
            ("SESSION_DRIVER", "memory"),
            ("SMS_SENDER", "log"),
            ("WORKFLOW_STORE", "memory"),
        ])
        .refresh_database()
}
