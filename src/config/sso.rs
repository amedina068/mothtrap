//! The login with an identity provider (`OpenID` Connect). `docs/sso.md` describes the variables.

use std::net::IpAddr;

use laravel::config::{Env, Section};
use url::{Host, Url};

pub const ISSUER: &str = "OIDC_ISSUER";
pub const CLIENT_ID: &str = "OIDC_CLIENT_ID";
pub const CLIENT_SECRET: &str = "OIDC_CLIENT_SECRET";

/// The issuer of Google.
pub const GOOGLE: &str = "https://accounts.google.com";

/// The issuer paths of Microsoft that accept the accounts of each tenant.
const MICROSOFT_SHARED: [&str; 3] = ["common", "organizations", "consumers"];

/// The tenant of all personal Microsoft accounts. It is `consumers` with another name.
const MICROSOFT_PERSONAL: &str = "9188040d-6c67-4c5b-b112-36a304b66dad";

const MICROSOFT_HOSTS: [&str; 4] = [
    "login.microsoftonline.com",
    "login.microsoftonline.us",
    "login.partner.microsoftonline.cn",
    "sts.windows.net",
];

/// The `OIDC_*` variables. The section `social` of the framework holds the client secret, and hides
/// it in each debug text. So this section keeps only if the secret is set.
#[derive(Debug, Clone, Section)]
pub struct Sso {
    /// The issuer of the identity provider, for example `https://accounts.google.com`.
    #[env("OIDC_ISSUER")]
    pub issuer: Option<String>,
    #[env("OIDC_CLIENT_ID")]
    pub client_id: Option<String>,
    #[env(with = secret_is_set)]
    pub client_secret_is_set: bool,
    /// The email domains whose users get an account at the first login, as a comma-separated list.
    #[env("OIDC_ALLOWED_DOMAINS")]
    pub allowed_domains: Option<String>,
}

/// What the variables say.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Setup {
    /// No variable has a value.
    Off,
    /// One or two of the three variables have a value. The list names the others.
    Incomplete(Vec<&'static str>),
    /// The three variables have a value, but the issuer cannot be used. The text says why.
    Refused(String),
    On {
        issuer: String,
        client_id: String,
    },
}

impl Sso {
    pub fn setup(&self) -> Setup {
        let issuer = present(self.issuer.as_deref());
        let client_id = present(self.client_id.as_deref());
        let missing: Vec<&'static str> = [
            (ISSUER, issuer.is_some()),
            (CLIENT_ID, client_id.is_some()),
            (CLIENT_SECRET, self.client_secret_is_set),
        ]
        .into_iter()
        .filter_map(|(name, is_set)| (!is_set).then_some(name))
        .collect();

        match (issuer, client_id) {
            _ if missing.len() == 3 => Setup::Off,
            (Some(issuer), Some(client_id)) if missing.is_empty() => match check_issuer(issuer) {
                Ok(()) => Setup::On {
                    issuer: issuer.to_owned(),
                    client_id: client_id.to_owned(),
                },
                Err(reason) => Setup::Refused(reason),
            },
            _ => Setup::Incomplete(missing),
        }
    }

    /// The domains of `OIDC_ALLOWED_DOMAINS`, in small letters, with no `@` at the start.
    pub fn domains(&self) -> Vec<String> {
        self.allowed_domains
            .as_deref()
            .unwrap_or_default()
            .split(',')
            .map(|domain| domain.trim().trim_start_matches('@').to_ascii_lowercase())
            .filter(|domain| !domain.is_empty())
            .collect()
    }
}

/// The tenant id in a Microsoft issuer, in small letters. `None` for another provider, and for a
/// path that is not the id of one tenant.
pub fn microsoft_tenant(issuer: &str) -> Option<String> {
    let url = Url::parse(issuer).ok()?;
    let host = url.host_str()?;

    if !MICROSOFT_HOSTS.contains(&host) {
        return None;
    }

    let tenant = url.path_segments()?.next()?.to_ascii_lowercase();

    uuid::Uuid::try_parse(&tenant).is_ok().then_some(tenant)
}

/// Whether `https` protects the URL, or the URL stays on this computer. The app sends the client
/// secret to these URLs, and it trusts the ID token because of the TLS connection.
pub fn is_protected(url: &Url) -> bool {
    match url.scheme() {
        "https" => url.host().is_some(),
        "http" => match url.host() {
            Some(Host::Domain(name)) => name == "localhost",
            Some(Host::Ipv4(address)) => IpAddr::V4(address).is_loopback(),
            Some(Host::Ipv6(address)) => IpAddr::V6(address).is_loopback(),
            None => false,
        },
        _ => false,
    }
}

fn check_issuer(issuer: &str) -> Result<(), String> {
    let Ok(url) = Url::parse(issuer) else {
        return Err(format!("{ISSUER} is not a URL."));
    };

    if !is_protected(&url) {
        return Err(format!("{ISSUER} must start with https://."));
    }

    if !url.username().is_empty() || url.password().is_some() || url.query().is_some() || url.fragment().is_some() {
        return Err(format!(
            "{ISSUER} must have no user name, no password, no query and no fragment."
        ));
    }

    let is_microsoft = url.host_str().is_some_and(|host| MICROSOFT_HOSTS.contains(&host));
    let tenant = url
        .path_segments()
        .and_then(|mut segments| segments.next())
        .unwrap_or_default()
        .to_ascii_lowercase();

    if is_microsoft && (MICROSOFT_SHARED.contains(&tenant.as_str()) || tenant == MICROSOFT_PERSONAL) {
        return Err(format!(
            "{ISSUER} accepts the Microsoft accounts of each tenant. The tenant id is necessary: use https://login.microsoftonline.com/<tenant id>/v2.0."
        ));
    }

    Ok(())
}

#[expect(clippy::unnecessary_wraps, reason = "the derive of the section needs this type")]
fn secret_is_set(env: &Env) -> Option<bool> {
    Some(present(env.get::<String>(CLIENT_SECRET).as_deref()).is_some())
}

fn present(value: Option<&str>) -> Option<&str> {
    value.map(str::trim).filter(|value| !value.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    const TENANT: &str = "11111111-2222-3333-4444-555555555555";

    fn sso(values: &[(&str, &str)]) -> Sso {
        Sso::from_env(&Env::from_iter(values.iter().copied()))
    }

    fn with_issuer(issuer: &str) -> Setup {
        sso(&[(ISSUER, issuer), (CLIENT_ID, "app"), (CLIENT_SECRET, "hush")]).setup()
    }

    #[test]
    fn three_values_turn_it_on() {
        assert_eq!(sso(&[]).setup(), Setup::Off);
        assert_eq!(sso(&[("OIDC_ALLOWED_DOMAINS", "example.com")]).setup(), Setup::Off);
        assert_eq!(
            with_issuer(" https://id.example.com "),
            Setup::On {
                issuer: "https://id.example.com".to_owned(),
                client_id: "app".to_owned(),
            }
        );
    }

    #[test]
    fn one_or_two_values_name_the_missing_variables() {
        assert_eq!(
            sso(&[(ISSUER, "https://id.example.com")]).setup(),
            Setup::Incomplete(vec![CLIENT_ID, CLIENT_SECRET])
        );
        assert_eq!(
            sso(&[
                (ISSUER, "https://id.example.com"),
                (CLIENT_ID, "app"),
                (CLIENT_SECRET, " ")
            ])
            .setup(),
            Setup::Incomplete(vec![CLIENT_SECRET])
        );
        assert_eq!(
            sso(&[(CLIENT_ID, "app"), (CLIENT_SECRET, "hush")]).setup(),
            Setup::Incomplete(vec![ISSUER])
        );
    }

    #[test]
    fn the_section_never_holds_the_secret() {
        let sso = sso(&[(CLIENT_SECRET, "hush-hush")]);

        assert!(sso.client_secret_is_set);
        assert!(!format!("{sso:?}").contains("hush-hush"));
    }

    #[test]
    fn the_issuer_needs_https_except_on_loopback() {
        for issuer in [
            "https://id.example.com/realms/acme",
            "https://10.0.0.4:8443/realms/acme",
            "http://localhost:8080/realms/acme",
            "http://127.0.0.1:8080",
            "http://[::1]:8080",
        ] {
            assert!(matches!(with_issuer(issuer), Setup::On { .. }), "{issuer}");
        }

        for issuer in [
            "http://id.example.com",
            "http://10.0.0.4:8080",
            "http://localhost.example.com",
            "ftp://id.example.com",
            "id.example.com",
            "https://user:pass@id.example.com",
            "https://id.example.com?x=1",
        ] {
            assert!(matches!(with_issuer(issuer), Setup::Refused(_)), "{issuer}");
        }
    }

    #[test]
    fn a_microsoft_issuer_needs_one_tenant() {
        for tenant in ["common", "Organizations", "consumers", MICROSOFT_PERSONAL] {
            let Setup::Refused(reason) = with_issuer(&format!("https://login.microsoftonline.com/{tenant}/v2.0"))
            else {
                panic!("{tenant}");
            };
            assert!(reason.contains("tenant id"), "{reason}");
        }

        let issuer = format!("https://login.microsoftonline.com/{TENANT}/v2.0");
        assert!(matches!(with_issuer(&issuer), Setup::On { .. }));
        assert_eq!(microsoft_tenant(&issuer).as_deref(), Some(TENANT));
        assert_eq!(microsoft_tenant(&format!("https://id.example.com/{TENANT}/v2.0")), None);
        assert_eq!(
            microsoft_tenant("https://login.microsoftonline.com/contoso.com/v2.0"),
            None
        );
        // The path of another provider can have the name "common".
        assert!(matches!(with_issuer("https://id.example.com/common"), Setup::On { .. }));
    }

    #[test]
    fn the_domains_are_a_clean_list() {
        let sso = sso(&[("OIDC_ALLOWED_DOMAINS", " Example.com, ,@acme.test")]);

        assert_eq!(sso.domains(), ["example.com", "acme.test"]);
    }
}
