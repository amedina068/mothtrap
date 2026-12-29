//! The checks of the ID token.
//!
//! Mothtrap does not check the signature, because the token comes from the token endpoint over TLS
//! (`OpenID` Connect Core 3.1.3.7). `config::sso` and `discovery` refuse a URL with no TLS, except
//! on this computer.

use std::fmt;

use serde_json::Value;

use crate::config::sso::{GOOGLE, microsoft_tenant};
use crate::support::crypto::constant_time_eq;

/// How far the clock of the provider can be from the clock of this server.
pub const CLOCK_TOLERANCE_SECONDS: i64 = 60;

/// The longest `sub` of the standard, and the size of the column.
const MAX_SUBJECT: usize = 255;

/// The claim that is not correct. The text has no value of the token.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClaimError {
    Issuer,
    Audience,
    AuthorizedParty,
    Expired,
    IssuedLater,
    Subject,
    Nonce,
    OldLogin,
    NoLoginTime,
}

impl fmt::Display for ClaimError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Issuer => "The `iss` of the ID token is not OIDC_ISSUER.",
            Self::Audience => "The `aud` of the ID token has no OIDC_CLIENT_ID.",
            Self::AuthorizedParty => "The `azp` of the ID token is not OIDC_CLIENT_ID.",
            Self::Expired => "The ID token has no `exp`, or it expired. Make sure that the clock is correct.",
            Self::IssuedLater => {
                "The ID token has no `iat`, or its `iat` is in the future. Make sure that the clock is correct."
            }
            Self::Subject => "The ID token has no usable `sub`.",
            Self::Nonce => "The `nonce` of the ID token is not the nonce of this login.",
            Self::OldLogin => "The `auth_time` of the ID token is before the start of the confirmation.",
            Self::NoLoginTime => {
                "The ID token has no `auth_time`, so nothing shows that the person logged in again. Read docs/sso.md."
            }
        })
    }
}

impl std::error::Error for ClaimError {}

/// Checks `iss`, `aud`, `azp`, `exp`, `iat` and `sub`. `now` is in Unix seconds.
pub fn check(claims: &Value, issuer: &str, client_id: &str, now: i64) -> Result<(), ClaimError> {
    if claims["iss"].as_str() != Some(issuer) {
        return Err(ClaimError::Issuer);
    }

    let audiences = claims["aud"].as_array();
    let is_for_mothtrap = match audiences {
        Some(audiences) => audiences.iter().any(|audience| audience.as_str() == Some(client_id)),
        None => claims["aud"].as_str() == Some(client_id),
    };
    if !is_for_mothtrap {
        return Err(ClaimError::Audience);
    }

    let many_audiences = audiences.is_some_and(|audiences| audiences.len() > 1);
    let party = &claims["azp"];
    if (many_audiences || !party.is_null()) && party.as_str() != Some(client_id) {
        return Err(ClaimError::AuthorizedParty);
    }

    if seconds(&claims["exp"]).is_none_or(|expires| expires <= now - CLOCK_TOLERANCE_SECONDS) {
        return Err(ClaimError::Expired);
    }

    if seconds(&claims["iat"]).is_none_or(|issued| issued > now + CLOCK_TOLERANCE_SECONDS) {
        return Err(ClaimError::IssuedLater);
    }

    match claims["sub"].as_str() {
        Some(subject) if !subject.trim().is_empty() && subject.len() <= MAX_SUBJECT => Ok(()),
        _ => Err(ClaimError::Subject),
    }
}

/// Checks that the token is for the login that this session started.
pub fn check_nonce(claims: &Value, nonce: &str) -> Result<(), ClaimError> {
    match claims["nonce"].as_str() {
        Some(found) if !nonce.is_empty() && constant_time_eq(found.as_bytes(), nonce.as_bytes()) => Ok(()),
        _ => Err(ClaimError::Nonce),
    }
}

/// Checks that the person logged in at the provider after `started_at`. With no `auth_time`, nothing
/// shows that the provider asked for the password again. Google never sends it, so there a person at
/// an open browser can confirm. `docs/sso.md` tells the operator.
pub fn check_fresh_login(claims: &Value, issuer: &str, started_at: i64) -> Result<(), ClaimError> {
    match &claims["auth_time"] {
        Value::Null if issuer == GOOGLE => Ok(()),
        Value::Null => Err(ClaimError::NoLoginTime),
        login if seconds(login).is_some_and(|at| at >= started_at - CLOCK_TOLERANCE_SECONDS) => Ok(()),
        _ => Err(ClaimError::OldLogin),
    }
}

/// The email of the token in small letters, only when the provider verified it.
///
/// Microsoft Entra ID does not send `email_verified`. A tenant controls the emails of its users, so
/// the email counts when the token is of the one tenant in the issuer. When the optional claim
/// `xms_edov` says that the tenant does not own the domain, the email does not count.
pub fn verified_email(claims: &Value, issuer: &str) -> Option<String> {
    let email = claims["email"].as_str()?.trim().to_ascii_lowercase();
    let (name, domain) = email.rsplit_once('@')?;
    let is_plain =
        !name.is_empty() && !domain.is_empty() && !email.chars().any(|c| c.is_whitespace() || c.is_control());

    let verified = match &claims["email_verified"] {
        Value::Bool(verified) => *verified,
        // Some providers send the boolean as a text.
        Value::String(verified) => verified == "true",
        Value::Null => is_of_the_one_tenant(claims, issuer),
        _ => false,
    };

    (is_plain && email.len() <= 255 && verified).then_some(email)
}

fn is_of_the_one_tenant(claims: &Value, issuer: &str) -> bool {
    let Some(tenant) = microsoft_tenant(issuer) else {
        return false;
    };
    let same_tenant = claims["tid"]
        .as_str()
        .is_some_and(|tid| tid.eq_ignore_ascii_case(&tenant));
    let domain_refused = match &claims["xms_edov"] {
        Value::Null => false,
        Value::Bool(owned) => !owned,
        Value::Number(owned) => owned.as_i64() != Some(1),
        Value::String(owned) => !(owned == "1" || owned.eq_ignore_ascii_case("true")),
        _ => true,
    };

    same_tenant && !domain_refused
}

/// A time claim. The standard also permits a fraction.
#[expect(clippy::float_cmp, reason = "the compare finds a value outside the range of i64")]
fn seconds(value: &Value) -> Option<i64> {
    value.as_i64().or_else(|| {
        let seconds = value.as_f64()?.trunc();
        ((seconds as i64) as f64 == seconds).then_some(seconds as i64)
    })
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    const ISSUER: &str = "https://id.example.com";
    const TENANT: &str = "11111111-2222-3333-4444-555555555555";
    const NOW: i64 = 1_800_000_000;

    fn with(changes: &Value) -> Value {
        let mut claims = json!({
            "iss": ISSUER, "aud": "app", "sub": "person-1", "exp": NOW + 300, "iat": NOW,
        });
        for (name, value) in changes.as_object().unwrap() {
            claims[name] = value.clone();
        }
        claims
    }

    fn result(changes: &Value) -> Result<(), ClaimError> {
        check(&with(changes), ISSUER, "app", NOW)
    }

    #[test]
    fn a_correct_token_passes() {
        assert_eq!(result(&json!({})), Ok(()));
        assert_eq!(result(&json!({ "azp": "app" })), Ok(()));
        assert_eq!(result(&json!({ "aud": ["app", "other"], "azp": "app" })), Ok(()));
        assert_eq!(result(&json!({ "exp": 1_800_000_300.5 })), Ok(()));
    }

    #[test]
    fn each_wrong_claim_is_refused() {
        for (changes, error) in [
            (json!({ "iss": "https://id.example.com/" }), ClaimError::Issuer),
            (json!({ "iss": null }), ClaimError::Issuer),
            (json!({ "aud": ["app", "other"] }), ClaimError::AuthorizedParty),
            (json!({ "aud": "other" }), ClaimError::Audience),
            (json!({ "aud": ["other"] }), ClaimError::Audience),
            (json!({ "aud": null }), ClaimError::Audience),
            (
                json!({ "aud": ["app", "other"], "azp": "other" }),
                ClaimError::AuthorizedParty,
            ),
            (json!({ "azp": "other" }), ClaimError::AuthorizedParty),
            (json!({ "exp": NOW - 60 }), ClaimError::Expired),
            (json!({ "exp": null }), ClaimError::Expired),
            (json!({ "exp": "1900000000" }), ClaimError::Expired),
            (json!({ "iat": NOW + 61 }), ClaimError::IssuedLater),
            (json!({ "iat": null }), ClaimError::IssuedLater),
            (json!({ "sub": "" }), ClaimError::Subject),
            (json!({ "sub": 7 }), ClaimError::Subject),
            (json!({ "sub": "x".repeat(256) }), ClaimError::Subject),
        ] {
            assert_eq!(result(&changes), Err(error), "{changes}");
        }
    }

    #[test]
    fn the_clock_can_be_one_minute_away() {
        assert_eq!(result(&json!({ "exp": NOW - 59 })), Ok(()));
        assert_eq!(result(&json!({ "iat": NOW + 60 })), Ok(()));
    }

    #[test]
    fn the_nonce_is_exact_and_necessary() {
        assert_eq!(check_nonce(&json!({ "nonce": "abc" }), "abc"), Ok(()));
        assert_eq!(check_nonce(&json!({ "nonce": "abd" }), "abc"), Err(ClaimError::Nonce));
        assert_eq!(check_nonce(&json!({}), "abc"), Err(ClaimError::Nonce));
        assert_eq!(check_nonce(&json!({ "nonce": "" }), ""), Err(ClaimError::Nonce));
    }

    #[test]
    fn an_old_login_does_not_confirm() {
        let fresh = |claims: Value| check_fresh_login(&claims, ISSUER, NOW);

        assert_eq!(fresh(json!({ "auth_time": NOW })), Ok(()));
        assert_eq!(fresh(json!({ "auth_time": NOW - 61 })), Err(ClaimError::OldLogin));
        assert_eq!(fresh(json!({ "auth_time": "now" })), Err(ClaimError::OldLogin));
        assert_eq!(fresh(json!({})), Err(ClaimError::NoLoginTime));
        assert_eq!(check_fresh_login(&json!({}), GOOGLE, NOW), Ok(()));
        assert_eq!(
            check_fresh_login(&json!({ "auth_time": NOW - 61 }), GOOGLE, NOW),
            Err(ClaimError::OldLogin)
        );
    }

    #[test]
    fn only_true_verifies_an_email() {
        let email = |verified: Value| {
            verified_email(
                &json!({ "email": " Ada@Example.com ", "email_verified": verified }),
                ISSUER,
            )
        };

        assert_eq!(email(json!(true)).as_deref(), Some("ada@example.com"));
        assert!(email(json!("true")).is_some());
        for refused in [json!(false), json!(null), json!("false"), json!(""), json!(1)] {
            assert_eq!(email(refused.clone()), None, "{refused}");
        }

        for wrong in ["ada", "@example.com", "ada@", "ada @example.com", "a\n@example.com"] {
            assert_eq!(
                verified_email(&json!({ "email": wrong, "email_verified": true }), ISSUER),
                None
            );
        }
    }

    #[test]
    fn a_missing_claim_is_good_only_for_the_one_microsoft_tenant() {
        let issuer = format!("https://login.microsoftonline.com/{TENANT}/v2.0");
        let email = |claims: Value| {
            let mut claims = claims;
            claims["email"] = json!("ada@example.com");
            verified_email(&claims, &issuer)
        };

        assert!(email(json!({ "tid": TENANT })).is_some());
        assert!(email(json!({ "tid": TENANT, "xms_edov": true })).is_some());
        assert!(email(json!({ "tid": TENANT, "xms_edov": "1" })).is_some());
        assert!(email(json!({ "tid": TENANT, "xms_edov": false })).is_none());
        assert!(email(json!({ "tid": TENANT, "xms_edov": "0" })).is_none());
        assert!(email(json!({ "tid": TENANT, "email_verified": false })).is_none());
        assert!(email(json!({ "tid": "99999999-2222-3333-4444-555555555555" })).is_none());
        assert!(email(json!({})).is_none());
        assert_eq!(
            verified_email(&json!({ "email": "ada@example.com", "tid": TENANT }), ISSUER),
            None
        );
    }
}
