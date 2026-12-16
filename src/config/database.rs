use laravel::config::database::{ConnectionConfig, Database, PostgresOptions, SqliteOptions};
use laravel::config::{self, Env};

/// The SQLite file when `DB_DATABASE` is not set, relative to the base path.
const DEFAULT_SQLITE_FILE: &str = "database/database.sqlite";

/// The ingest compares time columns as `YYYY-MM-DD HH:MM:SS` text, so the app stores whole seconds.
const TIME_PRECISION: u8 = 0;

/// The largest size of the SQLite WAL file that stays after a checkpoint: 64 MiB. Without a limit,
/// the WAL file keeps the size of its largest transaction. Each connection of the pool runs this
/// statement when it opens.
pub const SQLITE_JOURNAL_SIZE_LIMIT: &str = "PRAGMA journal_size_limit = 67108864";

/// The `sqlite` and `pgsql` connections. Both read the `DB_*` variables that the Rust ingest also
/// reads, so one `.env` file serves the two processes. `DB_CONNECTION` picks the connection, and
/// `DATABASE_URL`, when set, replaces the settings of that connection.
#[config::section]
fn database(env: &Env) -> Database {
    let mut database = Database {
        default: text(env, "DB_CONNECTION").unwrap_or_else(|| "sqlite".to_owned()),
        ..Database::default()
    };

    database
        .add_connection("sqlite", sqlite(env).time_precision(TIME_PRECISION))
        .add_connection("pgsql", pgsql(env).time_precision(TIME_PRECISION))
        .apply_env(env);

    database
}

fn sqlite(env: &Env) -> ConnectionConfig {
    let file = text(env, "DB_DATABASE").unwrap_or_else(|| DEFAULT_SQLITE_FILE.to_owned());

    ConnectionConfig::sqlite(SqliteOptions::new().filename(file).create_if_missing(true))
        .initialize(SQLITE_JOURNAL_SIZE_LIMIT)
}

fn pgsql(env: &Env) -> ConnectionConfig {
    let mut options = PostgresOptions::new()
        .host(text(env, "DB_HOST").unwrap_or_else(|| "127.0.0.1".to_owned()))
        .port(env.get("DB_PORT").unwrap_or(5432))
        .database(text(env, "DB_DATABASE").unwrap_or_else(|| "laravel".to_owned()))
        .username(text(env, "DB_USERNAME").unwrap_or_else(|| "root".to_owned()))
        .application_name("rustybar");

    if let Some(password) = text(env, "DB_PASSWORD") {
        options = options.password(password);
    }

    if let Some(search_path) = text(env, "DB_SEARCH_PATH") {
        options = options.options(format!("-c search_path={search_path}"));
    }

    ConnectionConfig::postgres(options)
}

/// A variable with a value. An empty value counts as no value, as in the ingest.
fn text(env: &Env, key: &str) -> Option<String> {
    env.get::<String>(key).filter(|value| !value.trim().is_empty())
}
