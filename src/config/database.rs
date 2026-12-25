use laravel::config::database::{ConnectionConfig, Database, PostgresOptions, SqliteOptions};
use laravel::config::{self, Config, Env};

/// The SQLite file when `DB_DATABASE` is not set, relative to the base path.
const DEFAULT_SQLITE_FILE: &str = "database/database.sqlite";

/// The ingest compares time columns as `YYYY-MM-DD HH:MM:SS` text, so the app stores whole seconds.
const TIME_PRECISION: u8 = 0;

/// The largest size of the SQLite WAL file that stays after a checkpoint: 64 MiB. Without a limit,
/// the WAL file keeps the size of its largest transaction. Each connection of the pool runs this
/// statement when it opens.
pub const SQLITE_JOURNAL_SIZE_LIMIT: &str = "PRAGMA journal_size_limit = 67108864";

/// Each commit of SQLite goes to the disk before it returns. The ingest removes a batch from the
/// spool after the commit, so with the `NORMAL` of the framework, a power loss could remove events
/// that the server accepted. It is on each connection, because the pool gives the ingest any of
/// them. An idle server commits about one time each second (the lock of the alert loop).
pub const SQLITE_SYNCHRONOUS: &str = "PRAGMA synchronous = FULL";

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
        .initialize(SQLITE_SYNCHRONOUS)
}

/// Turns the foreign keys off on each new connection of `sqlite`. Only `mothtrap migrate` uses
/// this (`app::for_command`). The web server, the workers and the other commands keep them on.
///
/// The framework checks each foreign key of the whole database after each migration on SQLite,
/// unless the keys are off on the connection already. With 500,000 events, one check used 10
/// seconds of processor time, and one old row with no parent stopped the upgrade.
///
/// A migration in a transaction runs with the keys off in all cases, so it loses only the check. A
/// migration on the connection has the keys off only here, so it must not need a cascade. The tests
/// run `migrate` with the keys on, so they do not find such a migration.
pub fn without_foreign_keys(config: &mut Config) {
    let database = config.section_mut::<Database>();

    if let Some(connection) = database.connections.remove("sqlite") {
        let connection = connection.initialize("PRAGMA foreign_keys = OFF");
        database.connections.insert("sqlite".to_owned(), connection);
    }
}

fn pgsql(env: &Env) -> ConnectionConfig {
    let mut options = PostgresOptions::new()
        .host(text(env, "DB_HOST").unwrap_or_else(|| "127.0.0.1".to_owned()))
        .port(env.get("DB_PORT").unwrap_or(5432))
        .database(text(env, "DB_DATABASE").unwrap_or_else(|| "laravel".to_owned()))
        .username(text(env, "DB_USERNAME").unwrap_or_else(|| "root".to_owned()))
        .application_name("mothtrap");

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
