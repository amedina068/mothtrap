use std::num::NonZeroU32;
use std::path::{Path, PathBuf};

use laravel::config::Section;

use crate::config::env_names::{self, OldName};

/// The settings of Mothtrap itself. Each `MOTHTRAP_*` variable of v0.4.0 also reads its old
/// `RUSTYBAR_*` name (see `env_names`). A variable that is newer than v0.5.0 has no old name.
#[derive(Debug, Clone, Section)]
pub struct Mothtrap {
    /// The file that holds the nonce of the setup token.
    #[env(with = setup_nonce_file)]
    pub setup_nonce_file: Option<String>,
    /// The file of the app key in the Docker image. The nonce file goes next to it.
    #[env("APP_KEY_FILE")]
    pub app_key_file: Option<String>,
    /// Lets a webhook channel send to a private network (RFC 1918, CGNAT, IPv6 ULA). Loopback,
    /// link-local and metadata addresses stay blocked.
    #[env(with = allow_private_webhooks, default = false)]
    pub allow_private_webhooks: bool,
    /// The requests a minute of each user on the REST API. 0 is an error of the env, so the app
    /// does not start.
    #[env(with = api_rate_limit, default = NonZeroU32::new(300).expect("300 is not 0"))]
    pub api_rate_limit: NonZeroU32,
    /// Serves the instance-admin MCP server over HTTP at `/mcp/admin`. The stdio server
    /// (`mcp:start mothtrap-admin`) does not need it.
    #[env("MCP_ADMIN_ENABLED", default = false)]
    pub mcp_admin_enabled: bool,
    /// The ingest of this process. False when another container runs the ingest.
    #[env(with = ingest_enabled, default = true)]
    pub ingest_enabled: bool,
    /// The health URL of the ingest that `status` and `doctor` call. The
    /// default is `/healthz` of the server of this app (`SERVER_HOST` and `SERVER_PORT`).
    #[env(with = ingest_health_url)]
    pub ingest_health_url: Option<String>,
    /// The version of the Docker image. The default is the version of the crate.
    #[env("APP_VERSION")]
    pub app_version: Option<String>,
    /// The name of the container of this app. `install.sh` and the compose files set it. The
    /// app prints it in the `docker exec` commands that it shows. The default is `mothtrap`.
    #[env(with = container)]
    pub container: Option<String>,
    /// The prefix of the short issue id, for example `MOTH` in `MOTH-48213`. A value that is not
    /// valid stops the start of the app.
    #[env("MOTHTRAP_ISSUE_PREFIX", default = IssuePrefix::default())]
    pub issue_prefix: IssuePrefix,
    /// The folder of the uploaded source maps. A relative path starts at the base path. The
    /// default is `storage/app/source-maps`.
    #[env("MOTHTRAP_SOURCE_MAP_DIR")]
    pub source_map_dir: Option<String>,
    /// The most megabytes of source maps that one project can hold.
    #[env("MOTHTRAP_SOURCE_MAP_PROJECT_MB", default = 1024)]
    pub source_map_project_mb: u64,
    /// The most megabytes of parsed source maps that the ingest worker keeps in memory.
    #[env("MOTHTRAP_SOURCE_MAP_CACHE_MB", default = 256)]
    pub source_map_cache_mb: u64,
    /// The old `RUSTYBAR_*` names that have a value. The server logs a warning for them at start,
    /// and `doctor` lists them.
    #[env(with = env_names::in_use)]
    pub old_env_names: Vec<OldName>,
}

env_names::readers! {
    setup_nonce_file => "MOTHTRAP_SETUP_NONCE_FILE",
    allow_private_webhooks => "MOTHTRAP_ALLOW_PRIVATE_WEBHOOKS",
    api_rate_limit => "MOTHTRAP_API_RATE_LIMIT",
    ingest_enabled => "MOTHTRAP_INGEST",
    ingest_health_url => "MOTHTRAP_INGEST_HEALTH_URL",
    container => "MOTHTRAP_CONTAINER",
}

impl Mothtrap {
    /// The nonce file: `MOTHTRAP_SETUP_NONCE_FILE`, else `setup_nonce` next to `APP_KEY_FILE`,
    /// else `storage/app/private/setup_nonce`.
    pub fn setup_nonce_path(&self) -> PathBuf {
        if let Some(file) = present(self.setup_nonce_file.as_deref()) {
            return from_base_path(file);
        }

        if let Some(key_file) = present(self.app_key_file.as_deref()) {
            let folder = Path::new(key_file).parent().unwrap_or_else(|| Path::new("."));

            return from_base_path(&folder.join("setup_nonce").to_string_lossy());
        }

        from_base_path("storage/app/private/setup_nonce")
    }
}

impl Mothtrap {
    /// The folder of the uploaded source maps: `MOTHTRAP_SOURCE_MAP_DIR`, else
    /// `storage/app/source-maps`.
    pub fn source_map_path(&self) -> PathBuf {
        from_base_path(present(self.source_map_dir.as_deref()).unwrap_or("storage/app/source-maps"))
    }
}

/// The prefix of the short issue id: a capital letter, then 1 to 9 capital letters or digits.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IssuePrefix(String);

impl IssuePrefix {
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl Default for IssuePrefix {
    fn default() -> Self {
        Self("MOTH".to_owned())
    }
}

impl std::fmt::Display for IssuePrefix {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.0)
    }
}

impl std::str::FromStr for IssuePrefix {
    type Err = &'static str;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        let mut chars = value.chars();
        let starts_with_letter = chars.next().is_some_and(|first| first.is_ascii_uppercase());
        let rest_is_valid = chars.all(|char| char.is_ascii_uppercase() || char.is_ascii_digit());

        if starts_with_letter && rest_is_valid && (2..=10).contains(&value.len()) {
            Ok(Self(value.to_owned()))
        } else {
            Err("use 2 to 10 capital letters (A-Z) or digits that start with a letter, for example MOTH")
        }
    }
}

fn present(value: Option<&str>) -> Option<&str> {
    value.filter(|value| !value.trim().is_empty())
}

fn from_base_path(path: &str) -> PathBuf {
    let path = Path::new(path);

    if path.is_absolute() {
        path.to_path_buf()
    } else {
        laravel::config().app.base_path.join(path)
    }
}

#[cfg(test)]
mod tests {
    use laravel::config::Env;

    use super::{IssuePrefix, Mothtrap};

    #[test]
    fn the_api_rate_limit_must_not_be_zero() {
        let env = Env::from_iter([("MOTHTRAP_API_RATE_LIMIT", "0")]);
        let _ = Mothtrap::from_env(&env);

        let error = env.validate().unwrap_err().to_string();
        assert!(error.contains("MOTHTRAP_API_RATE_LIMIT"), "{error}");
    }

    #[test]
    fn the_api_rate_limit_reads_the_env() {
        let env = Env::from_iter([("MOTHTRAP_API_RATE_LIMIT", "120")]);
        assert_eq!(Mothtrap::from_env(&env).api_rate_limit.get(), 120);
        assert!(env.validate().is_ok());

        let old = Env::from_iter([("RUSTYBAR_API_RATE_LIMIT", "90")]);
        assert_eq!(Mothtrap::from_env(&old).api_rate_limit.get(), 90);

        let defaults = Env::from_iter::<[(&str, &str); 0]>([]);
        assert_eq!(Mothtrap::from_env(&defaults).api_rate_limit.get(), 300);
    }

    #[test]
    fn the_section_lists_the_old_names() {
        let env = Env::from_iter([("RUSTYBAR_INGEST", "false"), ("RUSTYBAR_CONTAINER", "errors")]);
        let section = Mothtrap::from_env(&env);

        assert!(!section.ingest_enabled);
        assert_eq!(section.container.as_deref(), Some("errors"));
        let old: Vec<&str> = section.old_env_names.iter().map(|name| name.old.as_str()).collect();
        assert_eq!(old, ["RUSTYBAR_INGEST", "RUSTYBAR_CONTAINER"]);
        let new = Mothtrap::from_env(&Env::from_iter([("MOTHTRAP_INGEST", "false")]));
        assert_eq!(new.old_env_names, []);
    }

    #[test]
    fn the_issue_prefix_reads_the_env() {
        let defaults = Env::from_iter::<[(&str, &str); 0]>([]);
        assert_eq!(Mothtrap::from_env(&defaults).issue_prefix.as_str(), "MOTH");

        for value in ["SHOP", "AB", "A1", "ABCDEFGHIJ", "S3CRET"] {
            let env = Env::from_iter([("MOTHTRAP_ISSUE_PREFIX", value)]);
            assert_eq!(Mothtrap::from_env(&env).issue_prefix.as_str(), value);
            assert!(env.validate().is_ok(), "{value}");
        }
    }

    #[test]
    fn an_issue_prefix_that_is_not_valid_stops_the_start() {
        for value in ["shop-1", "shop", "M", "1AB", "ABCDEFGHIJK", "MO TH", "MOTH-", "ÄB"] {
            let env = Env::from_iter([("MOTHTRAP_ISSUE_PREFIX", value)]);
            assert_eq!(Mothtrap::from_env(&env).issue_prefix, IssuePrefix::default());

            let error = env.validate().unwrap_err().to_string();
            assert!(error.contains("MOTHTRAP_ISSUE_PREFIX"), "{value}: {error}");
            assert!(error.contains("for example MOTH"), "{value}: {error}");
        }
    }
}
