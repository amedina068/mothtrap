//! The settings of the ingest, from the `MOTHTRAP_*` variables. Each variable also reads its old
//! `RUSTYBAR_*` name (see `config::env_names`).

use std::path::PathBuf;
use std::time::Duration;

use laravel::config::Section;

use crate::config::env_names;

/// The folder of the uploaded source maps when the app sets none, relative to the base path.
pub const DEFAULT_SOURCE_MAP_DIR: &str = "storage/app/source-maps";
/// The default bound of the cache of parsed source maps, in MiB.
pub const DEFAULT_SOURCE_MAP_CACHE_MB: u64 = 256;
/// The spool folder when `MOTHTRAP_SPOOL_DIR` is not set, relative to the base path.
pub const DEFAULT_SPOOL_DIR: &str = "storage/app/spool";
/// The spool limit in MiB when `MOTHTRAP_SPOOL_MAX_MB` is not set.
pub const DEFAULT_SPOOL_MAX_MB: u64 = 512;
/// The events of one database transaction. SQLite has one writer, so a batch must stay short.
pub const DEFAULT_BATCH_SIZE: usize = 500;
/// The events that a project accepts each minute when its key and the project have no rate
/// limit. `MOTHTRAP_DEFAULT_RATE_LIMIT` changes it.
pub const DEFAULT_RATE_LIMIT: i64 = 1000;
/// The events that one client address can send each minute with a browser key, on the v1 route.
/// A browser key is public, so this limit comes before the limits of the key and the project.
/// `MOTHTRAP_BROWSER_RATE_LIMIT` changes it.
pub const DEFAULT_BROWSER_RATE_LIMIT: i64 = 100;
/// The part of the spool, in percent, that one project can fill.
/// `MOTHTRAP_SPOOL_PROJECT_MAX_PERCENT` changes it.
pub const DEFAULT_SPOOL_PROJECT_MAX_PERCENT: u64 = 50;
/// The time between two schema checks while the worker waits for the schema.
pub const DEFAULT_SCHEMA_POLL: Duration = Duration::from_secs(2);
/// The time that a request waits for a decode slot. Then it gets 429.
pub const DEFAULT_DECODE_WAIT: Duration = Duration::from_secs(1);
/// Half of one CPU for the signatures of one key. A loop of 240 events of 40 KB each second needs
/// about 300 ms.
pub const DEFAULT_SIGN_BUDGET: Duration = Duration::from_millis(500);
/// The time that the ingest waits for one read of a request body. Then the request gets 408.
pub const DEFAULT_BODY_TIMEOUT: Duration = Duration::from_secs(30);

/// The raw `MOTHTRAP_*` variables of the ingest. `settings` checks them. An empty value is the
/// same as no value.
#[derive(Debug, Clone, Section)]
pub struct IngestConfig {
    /// The spool folder. Relative paths start at the base path.
    #[env(with = spool_dir)]
    pub spool_dir: Option<String>,
    /// The spool limit in MiB.
    #[env(with = spool_max_mb)]
    pub spool_max_mb: Option<String>,
    /// The events of one database transaction.
    #[env(with = batch)]
    pub batch: Option<String>,
    /// The events of a project each minute when its key and the project have no limit.
    #[env(with = default_rate_limit)]
    pub default_rate_limit: Option<String>,
    /// The part of the spool, in percent, that one project can fill.
    #[env(with = spool_project_max_percent)]
    pub spool_project_max_percent: Option<String>,
    /// The events of one client address each minute with a browser key.
    #[env(with = browser_rate_limit)]
    pub browser_rate_limit: Option<String>,
}

env_names::readers! {
    spool_dir => "MOTHTRAP_SPOOL_DIR",
    spool_max_mb => "MOTHTRAP_SPOOL_MAX_MB",
    batch => "MOTHTRAP_INGEST_BATCH",
    default_rate_limit => "MOTHTRAP_DEFAULT_RATE_LIMIT",
    spool_project_max_percent => "MOTHTRAP_SPOOL_PROJECT_MAX_PERCENT",
    browser_rate_limit => "MOTHTRAP_BROWSER_RATE_LIMIT",
}

impl IngestConfig {
    /// Whether `MOTHTRAP_SPOOL_DIR` has a value.
    pub fn has_spool_dir(&self) -> bool {
        present(self.spool_dir.as_ref()).is_some()
    }

    /// The default rate limit that the dashboard shows. It is the value that the ingest uses, and
    /// `None` means no limit. A page reads it here and not from `Ingest`, because `Ingest` locks
    /// the spool folder: a page must open also when the ingest cannot start. With a wrong value
    /// the ingest does not start, and the page shows the built-in default.
    pub fn page_rate_limit(&self) -> Option<i64> {
        let limit = present(self.default_rate_limit.as_ref())
            .and_then(parse_rate_limit)
            .unwrap_or(DEFAULT_RATE_LIMIT);

        (limit > 0).then_some(limit)
    }

    /// The checked settings, or the text of the first wrong variable. A relative spool folder
    /// starts at `base_path`.
    pub fn settings(&self, base_path: &std::path::Path) -> Result<Settings, String> {
        Settings::from_lookup(|name| {
            let value = match name {
                "MOTHTRAP_SPOOL_DIR" => &self.spool_dir,
                "MOTHTRAP_SPOOL_MAX_MB" => &self.spool_max_mb,
                "MOTHTRAP_INGEST_BATCH" => &self.batch,
                "MOTHTRAP_DEFAULT_RATE_LIMIT" => &self.default_rate_limit,
                "MOTHTRAP_SPOOL_PROJECT_MAX_PERCENT" => &self.spool_project_max_percent,
                "MOTHTRAP_BROWSER_RATE_LIMIT" => &self.browser_rate_limit,
                _ => return None,
            };
            value.clone()
        })
        .map(|mut settings| {
            if settings.spool_dir.is_relative() {
                settings.spool_dir = base_path.join(&settings.spool_dir);
            }
            settings
        })
    }
}

/// `None` is a wrong value, and 0 is no limit.
fn parse_rate_limit(value: &str) -> Option<i64> {
    value.parse().ok().filter(|limit| *limit >= 0)
}

fn present(value: Option<&String>) -> Option<&str> {
    value.map(|value| value.trim()).filter(|value| !value.is_empty())
}

/// The settings of the ingest.
#[derive(Debug, Clone)]
pub struct Settings {
    pub spool_dir: PathBuf,
    pub spool_max_bytes: u64,
    pub batch_size: usize,
    /// The rate limit of a project when its key and the project have no limit. None means no
    /// limit.
    pub default_rate_limit: Option<i64>,
    /// The events of one client address each minute with a browser key. None means no limit.
    pub browser_rate_limit: Option<i64>,
    /// The part of the spool, in percent, that one project can fill.
    pub spool_project_max_percent: u64,
    /// The decodes that can run at the same time: two for each CPU.
    pub decode_slots: usize,
    /// The time that a request waits for a decode slot.
    pub decode_wait: Duration,
    /// The CPU time that the signatures of one key can use in one second.
    pub sign_budget: Duration,
    /// The time that the ingest waits for one read of a request body.
    pub body_timeout: Duration,
    /// The time between two schema checks while the worker waits for the schema. A test sets 0,
    /// so it does not wait for the next check.
    pub schema_poll: Duration,
    /// The folder of the uploaded source maps (`MOTHTRAP_SOURCE_MAP_DIR` of the app).
    pub source_map_dir: PathBuf,
    /// The bound of the cache of parsed source maps (`MOTHTRAP_SOURCE_MAP_CACHE_MB` of the app).
    pub source_map_cache_bytes: u64,
}

impl Settings {
    pub fn new(spool_dir: impl Into<PathBuf>) -> Self {
        let cpus = std::thread::available_parallelism().map_or(1, usize::from);
        Self {
            spool_dir: spool_dir.into(),
            spool_max_bytes: DEFAULT_SPOOL_MAX_MB * 1024 * 1024,
            batch_size: DEFAULT_BATCH_SIZE,
            default_rate_limit: Some(DEFAULT_RATE_LIMIT),
            browser_rate_limit: Some(DEFAULT_BROWSER_RATE_LIMIT),
            spool_project_max_percent: DEFAULT_SPOOL_PROJECT_MAX_PERCENT,
            decode_slots: cpus * 2,
            decode_wait: DEFAULT_DECODE_WAIT,
            sign_budget: DEFAULT_SIGN_BUDGET,
            body_timeout: DEFAULT_BODY_TIMEOUT,
            schema_poll: DEFAULT_SCHEMA_POLL,
            source_map_dir: PathBuf::from(DEFAULT_SOURCE_MAP_DIR),
            source_map_cache_bytes: DEFAULT_SOURCE_MAP_CACHE_MB * 1024 * 1024,
        }
    }

    /// The share of the spool of one project, in bytes.
    pub fn spool_project_max_bytes(&self) -> u64 {
        (self.spool_max_bytes.saturating_mul(self.spool_project_max_percent) / 100).max(1)
    }

    /// Reads `MOTHTRAP_SPOOL_DIR`, `MOTHTRAP_SPOOL_MAX_MB`, `MOTHTRAP_INGEST_BATCH`,
    /// `MOTHTRAP_DEFAULT_RATE_LIMIT`, `MOTHTRAP_SPOOL_PROJECT_MAX_PERCENT`,
    /// and `MOTHTRAP_BROWSER_RATE_LIMIT`. An empty value is the same as no value.
    pub fn from_lookup(get: impl Fn(&str) -> Option<String>) -> Result<Self, String> {
        let var = |name: &str| {
            get(name)
                .map(|value| value.trim().to_owned())
                .filter(|value| !value.is_empty())
        };
        let mut settings = Settings::new(var("MOTHTRAP_SPOOL_DIR").unwrap_or_else(|| DEFAULT_SPOOL_DIR.into()));
        if let Some(value) = var("MOTHTRAP_SPOOL_MAX_MB") {
            let mb: u64 = value.parse().ok().filter(|mb| *mb > 0).ok_or_else(|| {
                format!(
                    "MOTHTRAP_SPOOL_MAX_MB is \"{value}\". Use a number of MiB that is more than 0, for example 512."
                )
            })?;
            settings.spool_max_bytes = mb.checked_mul(1024 * 1024).ok_or_else(|| {
                format!(
                    "MOTHTRAP_SPOOL_MAX_MB is \"{value}\". Use a number of MiB that is more than 0, for example 512."
                )
            })?;
        }
        if let Some(value) = var("MOTHTRAP_INGEST_BATCH") {
            settings.batch_size = value.parse().ok().filter(|n| *n > 0).ok_or_else(|| {
                format!("MOTHTRAP_INGEST_BATCH is \"{value}\". Use a number that is more than 0, for example 500.")
            })?;
        }
        if let Some(value) = var("MOTHTRAP_DEFAULT_RATE_LIMIT") {
            let limit = parse_rate_limit(&value).ok_or_else(|| {
                format!(
                    "MOTHTRAP_DEFAULT_RATE_LIMIT is \"{value}\". Use the events of a project each minute, for example 1000. Use 0 for no default limit."
                )
            })?;
            settings.default_rate_limit = (limit > 0).then_some(limit);
        }
        if let Some(value) = var("MOTHTRAP_BROWSER_RATE_LIMIT") {
            let limit: i64 = value.parse().ok().filter(|n| *n >= 0).ok_or_else(|| {
                format!(
                    "MOTHTRAP_BROWSER_RATE_LIMIT is \"{value}\". Use the events of one client address each minute, for example 100. Use 0 for no limit."
                )
            })?;
            settings.browser_rate_limit = (limit > 0).then_some(limit);
        }
        if let Some(value) = var("MOTHTRAP_SPOOL_PROJECT_MAX_PERCENT") {
            settings.spool_project_max_percent =
                value.parse().ok().filter(|n| (1..=100).contains(n)).ok_or_else(|| {
                    format!(
                        "MOTHTRAP_SPOOL_PROJECT_MAX_PERCENT is \"{value}\". Use a number from 1 to 100, for example 50."
                    )
                })?;
        }
        Ok(settings)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_page_shows_the_default_rate_limit_that_the_ingest_uses() {
        for (value, expected) in [
            (None, Some(1000)),
            (Some(" "), Some(1000)),
            (Some("250"), Some(250)),
            (Some("0"), None),
            // The ingest does not start with a wrong value, but the page opens.
            (Some("many"), Some(1000)),
        ] {
            let config = IngestConfig {
                spool_dir: None,
                spool_max_mb: None,
                batch: None,
                default_rate_limit: value.map(Into::into),
                spool_project_max_percent: None,
                browser_rate_limit: None,
            };
            assert_eq!(config.page_rate_limit(), expected, "{value:?}");

            if let Ok(settings) = config.settings(std::path::Path::new("/")) {
                assert_eq!(settings.default_rate_limit, expected, "{value:?}");
            }
        }
    }

    #[test]
    fn the_abuse_settings_read_the_environment() {
        let settings = Settings::from_lookup(|name| match name {
            "MOTHTRAP_DEFAULT_RATE_LIMIT" => Some("250".into()),
            "MOTHTRAP_SPOOL_PROJECT_MAX_PERCENT" => Some("30".into()),
            _ => None,
        })
        .unwrap();
        assert_eq!(settings.default_rate_limit, Some(250));
        assert_eq!(settings.spool_project_max_percent, 30);

        let defaults = Settings::from_lookup(|_| None).unwrap();
        assert_eq!(defaults.default_rate_limit, Some(1000));
        assert_eq!(defaults.browser_rate_limit, Some(100));
        assert_eq!(defaults.spool_project_max_percent, 50);
        assert!(defaults.decode_slots >= 2);

        // 0 turns the default rate limit off.
        let off = Settings::from_lookup(|name| (name == "MOTHTRAP_DEFAULT_RATE_LIMIT").then(|| "0".into())).unwrap();
        assert_eq!(off.default_rate_limit, None);

        for value in ["x", "-1"] {
            assert!(
                Settings::from_lookup(|name| (name == "MOTHTRAP_DEFAULT_RATE_LIMIT").then(|| value.into())).is_err(),
                "{value}"
            );
            let error = Settings::from_lookup(|name| (name == "MOTHTRAP_BROWSER_RATE_LIMIT").then(|| value.into()))
                .unwrap_err();
            assert!(error.starts_with("MOTHTRAP_BROWSER_RATE_LIMIT is"), "{error}");
        }

        // The limit of a browser address: a number, and 0 turns it off.
        let browser = |value: &'static str| {
            Settings::from_lookup(|name| (name == "MOTHTRAP_BROWSER_RATE_LIMIT").then(|| value.into()))
                .unwrap()
                .browser_rate_limit
        };
        assert_eq!(browser("30"), Some(30));
        assert_eq!(browser("0"), None);
        for value in ["0", "101", "x"] {
            assert!(
                Settings::from_lookup(|name| (name == "MOTHTRAP_SPOOL_PROJECT_MAX_PERCENT").then(|| value.into()))
                    .is_err(),
                "{value}"
            );
        }
    }

    #[test]
    fn the_settings_read_the_environment() {
        let settings = Settings::from_lookup(|name| match name {
            "MOTHTRAP_SPOOL_DIR" => Some("/tmp/spool".into()),
            "MOTHTRAP_SPOOL_MAX_MB" => Some("64".into()),
            _ => None,
        })
        .unwrap();
        assert_eq!(settings.spool_dir, PathBuf::from("/tmp/spool"));
        assert_eq!(settings.spool_max_bytes, 64 * 1024 * 1024);
        assert_eq!(settings.batch_size, DEFAULT_BATCH_SIZE);

        let defaults = Settings::from_lookup(|_| None).unwrap();
        assert_eq!(defaults.spool_dir, PathBuf::from(DEFAULT_SPOOL_DIR));
        assert_eq!(defaults.spool_max_bytes, 512 * 1024 * 1024);

        // An empty value is no value.
        let empty = Settings::from_lookup(|name| (name == "MOTHTRAP_SPOOL_MAX_MB").then(String::new)).unwrap();
        assert_eq!(empty.spool_max_bytes, 512 * 1024 * 1024);

        assert!(Settings::from_lookup(|name| (name == "MOTHTRAP_SPOOL_MAX_MB").then(|| "x".into())).is_err());
        // The size in bytes does not fit in a u64: the same error, not a wrap or a panic.
        let huge = (u64::MAX / 1024).to_string();
        let error = Settings::from_lookup(|name| (name == "MOTHTRAP_SPOOL_MAX_MB").then(|| huge.clone())).unwrap_err();
        assert!(error.starts_with("MOTHTRAP_SPOOL_MAX_MB is"), "{error}");
    }
}
