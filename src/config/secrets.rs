//! The values of the secret settings. The admin MCP server hides them in the texts that it returns.

use std::cmp::Reverse;
use std::fmt;

use laravel::config::{Env, Section};
use percent_encoding::percent_decode_str;

/// The variables whose full value is a secret.
const SECRETS: [&str; 8] = [
    "APP_KEY",
    "AWS_SECRET_ACCESS_KEY",
    "AWS_SESSION_TOKEN",
    "DB_PASSWORD",
    "MAIL_PASSWORD",
    "OIDC_CLIENT_SECRET",
    "REDIS_PASSWORD",
    "RESEND_API_KEY",
];

/// The variables with one URL. Only the password of the URL is a secret.
const URLS: [&str; 2] = ["DATABASE_URL", "DB_WRITE_URL"];

/// A shorter value is often a common word, so it stays in the text.
const SHORTEST: usize = 6;

/// The values of the secret settings, the longest first. A value can be a part of a longer one.
#[derive(Clone, Section)]
pub struct SecretValues {
    #[env(with = read)]
    values: Vec<String>,
}

impl SecretValues {
    pub fn iter(&self) -> impl Iterator<Item = &str> {
        self.values.iter().map(String::as_str)
    }
}

impl fmt::Debug for SecretValues {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("SecretValues([redacted])")
    }
}

#[expect(clippy::unnecessary_wraps, reason = "`#[env(with = ..)]` needs an `Option`")]
fn read(env: &Env) -> Option<Vec<String>> {
    let text = |name: &str| env.get::<String>(name).unwrap_or_default();
    let mut values: Vec<String> = SECRETS.iter().map(|name| text(name)).collect();

    values.extend(text("APP_PREVIOUS_KEYS").split(',').map(|key| key.trim().to_owned()));

    values.extend(URLS.iter().flat_map(|name| passwords(&text(name))));
    values.extend(text("DB_READ_HOSTS").split(',').flat_map(passwords));

    // The context of a log entry is JSON, where a value with `"` or `\` has another form.
    let escaped: Vec<String> = values.iter().map(|value| json_text(value)).collect();
    values.extend(escaped);
    values.retain(|value| value.len() >= SHORTEST);
    values.sort();
    values.dedup();
    values.sort_by_key(|value| Reverse(value.len()));

    Some(values)
}

/// The password of a URL, as the URL has it and decoded. Postgres also reads it from the query.
fn passwords(url: &str) -> Vec<String> {
    let Some((_, rest)) = url.split_once("://") else {
        return Vec::new();
    };
    let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
    let written = authority
        .rsplit_once('@')
        .and_then(|(user, _)| user.split_once(':'))
        .map(|(_, password)| password);
    let query = rest.split_once('?').map_or("", |(_, query)| query);

    written
        .into_iter()
        .flat_map(|password| {
            [
                password.to_owned(),
                percent_decode_str(password).decode_utf8_lossy().into_owned(),
            ]
        })
        .chain(
            form_urlencoded::parse(query.as_bytes())
                .filter(|(name, _)| name == "password")
                .map(|(_, password)| password.into_owned()),
        )
        .collect()
}

/// The value as the inside of a JSON string.
fn json_text(value: &str) -> String {
    let quoted = serde_json::Value::from(value).to_string();

    quoted[1..quoted.len() - 1].to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn values<const N: usize>(variables: [(&str, &str); N]) -> Vec<String> {
        read(&Env::from_iter(variables)).unwrap()
    }

    #[test]
    fn each_secret_setting_gives_its_value() {
        for name in SECRETS {
            assert_eq!(values([(name, "value-of-the-test")]), ["value-of-the-test"], "{name}");
        }
    }

    #[test]
    fn each_previous_key_is_one_value() {
        assert_eq!(
            values([("APP_PREVIOUS_KEYS", "older-key, oldest-key,")]),
            ["oldest-key", "older-key"]
        );
    }

    #[test]
    fn a_url_gives_only_its_password() {
        for name in URLS {
            assert_eq!(
                values([(
                    name,
                    "postgres://mothtrap:hunter22@db.internal:5432/mothtrap?sslmode=require"
                )]),
                ["hunter22"],
                "{name}"
            );
        }

        assert_eq!(
            values([(
                "DB_READ_HOSTS",
                "replica-1:5432,postgres://reader:hunter33@replica-2/app"
            )]),
            ["hunter33"]
        );
        assert_eq!(
            values([(
                "DATABASE_URL",
                "postgres://db.internal/mothtrap?user=app&password=hunter%2044"
            )]),
            ["hunter 44"]
        );
    }

    #[test]
    fn an_encoded_password_gives_both_forms() {
        assert_eq!(
            values([("DATABASE_URL", "postgres://app:p%40ss%2Fword@db/app")]),
            ["p%40ss%2Fword", "p@ss/word"]
        );
    }

    #[test]
    fn a_url_with_no_password_gives_nothing() {
        for url in [
            "sqlite::memory:",
            "sqlite:///data/database.sqlite",
            "postgres://app@db.internal:5432/app",
            "postgres://db.internal:5432/app?options=a:b@c",
        ] {
            assert_eq!(values([("DATABASE_URL", url)]), [""; 0], "{url}");
        }
    }

    #[test]
    fn a_password_with_a_comma_stays_whole() {
        assert_eq!(
            values([("DATABASE_URL", "postgres://app:left,right@db/app")]),
            ["left,right"]
        );
    }

    #[test]
    fn a_value_with_a_quote_gives_its_json_form() {
        assert_eq!(
            values([("DB_PASSWORD", r#"left"right"#)]),
            [r#"left\"right"#, r#"left"right"#]
        );
    }

    #[test]
    fn a_short_value_is_not_in_the_list() {
        assert_eq!(values([("DB_PASSWORD", "admin")]), [""; 0]);
    }

    #[test]
    fn the_debug_text_has_no_value() {
        let secrets = SecretValues {
            values: vec!["value-of-the-test".to_owned()],
        };

        assert_eq!(format!("{secrets:?}"), "SecretValues([redacted])");
    }
}
