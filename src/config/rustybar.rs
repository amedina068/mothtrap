use std::num::NonZeroU32;
use std::path::{Path, PathBuf};

use laravel::config::Section;

/// The settings of rustybar itself.
#[derive(Debug, Clone, Section)]
pub struct Rustybar {
    /// The file that holds the nonce of the setup token.
    #[env("RUSTYBAR_SETUP_NONCE_FILE")]
    pub setup_nonce_file: Option<String>,
    /// The file of the app key in the Docker image. The nonce file goes next to it.
    #[env("APP_KEY_FILE")]
    pub app_key_file: Option<String>,
    /// Lets a webhook channel send to a private network (RFC 1918, CGNAT, IPv6 ULA). Loopback,
    /// link-local and metadata addresses stay blocked.
    #[env("RUSTYBAR_ALLOW_PRIVATE_WEBHOOKS", default = false)]
    pub allow_private_webhooks: bool,
    /// The requests a minute of each user on the REST API. 0 is an error of the env, so the app
    /// does not start.
    #[env("RUSTYBAR_API_RATE_LIMIT", default = NonZeroU32::new(300).expect("300 is not 0"))]
    pub api_rate_limit: NonZeroU32,
    /// Serves the instance-admin MCP server over HTTP at `/mcp/admin`. The stdio server
    /// (`mcp:start rustybar-admin`) does not need it.
    #[env("MCP_ADMIN_ENABLED", default = false)]
    pub mcp_admin_enabled: bool,
    /// The ingest of this process. False when another container runs the ingest.
    #[env("RUSTYBAR_INGEST", default = true)]
    pub ingest_enabled: bool,
    /// The health URL of the ingest that `status` and `doctor` call. The
    /// default is `/healthz` of the server of this app (`SERVER_HOST` and `SERVER_PORT`).
    #[env("RUSTYBAR_INGEST_HEALTH_URL")]
    pub ingest_health_url: Option<String>,
    /// The version of the Docker image. The default is the version of the crate.
    #[env("APP_VERSION")]
    pub app_version: Option<String>,
    /// The name of the container of this app. `install.sh` and the compose files set it. The
    /// app prints it in the `docker exec` commands that it shows. The default is `rustybar`.
    #[env("RUSTYBAR_CONTAINER")]
    pub container: Option<String>,
}

impl Rustybar {
    /// The nonce file: `RUSTYBAR_SETUP_NONCE_FILE`, else `setup_nonce` next to `APP_KEY_FILE`,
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

    use super::Rustybar;

    #[test]
    fn the_api_rate_limit_must_not_be_zero() {
        let env = Env::from_iter([("RUSTYBAR_API_RATE_LIMIT", "0")]);
        let _ = Rustybar::from_env(&env);

        let error = env.validate().unwrap_err().to_string();
        assert!(error.contains("RUSTYBAR_API_RATE_LIMIT"), "{error}");
    }

    #[test]
    fn the_api_rate_limit_reads_the_env() {
        let env = Env::from_iter([("RUSTYBAR_API_RATE_LIMIT", "120")]);
        assert_eq!(Rustybar::from_env(&env).api_rate_limit.get(), 120);
        assert!(env.validate().is_ok());

        let defaults = Env::from_iter::<[(&str, &str); 0]>([]);
        assert_eq!(Rustybar::from_env(&defaults).api_rate_limit.get(), 300);
    }
}
