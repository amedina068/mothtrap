//! The JSON Web Token of a GitHub App: RS256 with `ring`, `iss` = the client id, `iat` = now minus
//! 60 s and `exp` = now plus 9 minutes. GitHub refuses a token that lives more than 10 minutes, and
//! the 60 s in the past allow for a small clock skew.
//!
//! GitHub gives the private key as a PKCS#1 PEM (`BEGIN RSA PRIVATE KEY`). A PKCS#8 PEM
//! (`BEGIN PRIVATE KEY`) also works.

use base64::Engine;
use base64::engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD};
use ring::rand::SystemRandom;
use ring::signature::{RSA_PKCS1_SHA256, RsaKeyPair};
use serde_json::json;

/// The seconds before now of `iat`.
pub const ISSUED_BEFORE: i64 = 60;

/// The seconds after now of `exp`.
pub const EXPIRES_AFTER: i64 = 9 * 60;

/// The private key is not an RSA key that `ring` can read. The text never holds the key.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KeyUnreadable;

impl std::fmt::Display for KeyUnreadable {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("The private key of the GitHub App is not a valid RSA key.")
    }
}

impl std::error::Error for KeyUnreadable {}

/// The signed token of the app for the Unix time `now`.
pub fn app_token(client_id: &str, private_key_pem: &str, now: i64) -> Result<String, KeyUnreadable> {
    let key = key_pair(private_key_pem)?;
    let header = URL_SAFE_NO_PAD.encode(json!({ "alg": "RS256", "typ": "JWT" }).to_string());
    let claims = URL_SAFE_NO_PAD.encode(
        json!({
            "iat": now - ISSUED_BEFORE,
            "exp": now + EXPIRES_AFTER,
            "iss": client_id,
        })
        .to_string(),
    );
    let message = format!("{header}.{claims}");
    let mut signature = vec![0; key.public().modulus_len()];

    key.sign(
        &RSA_PKCS1_SHA256,
        &SystemRandom::new(),
        message.as_bytes(),
        &mut signature,
    )
    .map_err(|_| KeyUnreadable)?;

    Ok(format!("{message}.{}", URL_SAFE_NO_PAD.encode(signature)))
}

/// Whether `ring` can read the private key.
pub fn is_readable(private_key_pem: &str) -> bool {
    key_pair(private_key_pem).is_ok()
}

fn key_pair(pem: &str) -> Result<RsaKeyPair, KeyUnreadable> {
    let (label, der) = pem_body(pem).ok_or(KeyUnreadable)?;

    match label.as_str() {
        "RSA PRIVATE KEY" => RsaKeyPair::from_der(&der).map_err(|_| KeyUnreadable),
        "PRIVATE KEY" => RsaKeyPair::from_pkcs8(&der).map_err(|_| KeyUnreadable),
        _ => Err(KeyUnreadable),
    }
}

/// The label and the DER bytes of the first PEM block.
fn pem_body(pem: &str) -> Option<(String, Vec<u8>)> {
    let begin = pem.find("-----BEGIN ")?;
    let rest = &pem[begin + "-----BEGIN ".len()..];
    let (label, rest) = rest.split_once("-----")?;
    let end_marker = format!("-----END {label}-----");
    let body = &rest[..rest.find(&end_marker)?];
    let base64: String = body.chars().filter(|character| !character.is_whitespace()).collect();

    STANDARD.decode(base64).ok().map(|der| (label.to_owned(), der))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_text_that_is_not_a_key_is_unreadable() {
        assert!(!is_readable(""));
        assert!(!is_readable(
            "-----BEGIN RSA PRIVATE KEY-----\nnot base64\n-----END RSA PRIVATE KEY-----"
        ));
        assert!(!is_readable(
            "-----BEGIN CERTIFICATE-----\nAAAA\n-----END CERTIFICATE-----"
        ));
        assert_eq!(app_token("Iv1.abc", "nothing", 0), Err(KeyUnreadable));
    }
}
