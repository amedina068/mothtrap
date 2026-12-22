//! The proxies, the hosts and the security headers, as `bootstrap/app.php` sets them in the PHP
//! app. `src/app.rs` calls [`configure`].

use laravel::config::Config;
use laravel::config::app::Environment;
use laravel::http::MiddlewareConfig;
use laravel::http::middleware::{SecurityHeaders, TrustHosts as FrameworkTrustHosts};

use super::proxy_trust::record_untrusted_forward;
use super::trust_hosts::TrustHosts;
use super::web_headers::{security_headers, track_signed_in_user};
use crate::config::trust::Trust;
use crate::ingest::http::except_ingest::ExceptIngest;

/// The bundled Caddy calls the app from these addresses.
pub const LOOPBACK_PROXIES: [&str; 2] = ["127.0.0.1", "::1"];

/// Trusts the `X-Forwarded-*` headers of the loopback proxy and of `TRUSTED_PROXIES`, answers only
/// for the trusted hosts, and puts the security headers on the `web` group only.
///
/// The framework `SecurityHeaders` is global middleware, so it also adds `X-Frame-Options` to the
/// API and the health check. The PHP app sends no web header there, so this function removes it.
pub fn configure(middleware: &mut MiddlewareConfig, config: &Config) {
    let trust = config.section::<Trust>();

    let proxies = trusted_proxies(&trust.proxies());
    if let Err(error) = middleware.try_trust_proxies(&proxies) {
        tracing::warn!(error = %format_args!("{error:#}"), "TRUSTED_PROXIES has an entry that is not valid. The app trusts only the loopback proxy.");
        middleware.trust_proxies(LOOPBACK_PROXIES);
    }

    let check_hosts = checks_hosts(&config.app.env);
    middleware
        // The kernel applies the proxy trust before each middleware, so this one sees the client
        // address.
        .append(record_untrusted_forward)
        .remove::<SecurityHeaders>()
        .remove::<FrameworkTrustHosts>()
        // An SDK can send to an internal host name, for example a Compose service, so the ingest
        // routes skip the check.
        .prepend(ExceptIngest(TrustHosts::new(
            &config.app.url,
            &trust.hosts(),
            check_hosts,
        )));

    middleware.web(|web| {
        // First in the group, so an error page (a 404, a 419 or a 500) also gets the headers.
        web.prepend(security_headers).append(track_signed_in_user);
    });
}

/// Whether the app refuses an unknown host. Only `APP_ENV=local` answers for each host, as in the
/// PHP app. The `testing` environment checks the host too.
pub fn checks_hosts(env: &Environment) -> bool {
    !env.is_local()
}

/// The loopback proxy and the extra proxies. A `*` trusts each proxy.
pub fn trusted_proxies(extra: &[String]) -> Vec<String> {
    if extra.iter().any(|proxy| proxy == "*") {
        return vec!["*".to_owned()];
    }

    LOOPBACK_PROXIES
        .iter()
        .map(|proxy| (*proxy).to_owned())
        .chain(extra.iter().cloned())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_loopback_proxy_is_always_trusted() {
        assert_eq!(trusted_proxies(&[]), ["127.0.0.1", "::1"]);
        assert_eq!(
            trusted_proxies(&["172.16.0.0/12".to_owned()]),
            ["127.0.0.1", "::1", "172.16.0.0/12"]
        );
    }

    #[test]
    fn only_the_local_environment_answers_for_each_host() {
        assert!(!checks_hosts(&Environment::Local));

        for env in [Environment::Testing, Environment::Staging, Environment::Production] {
            assert!(checks_hosts(&env), "{env:?}");
        }
    }

    #[test]
    fn a_star_trusts_each_proxy() {
        assert_eq!(trusted_proxies(&["10.0.0.1".to_owned(), "*".to_owned()]), ["*"]);
    }
}
