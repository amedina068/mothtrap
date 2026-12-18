//! The signature of a generic webhook:
//!
//! `X-Mothtrap-Signature: sha256=<hex HMAC-SHA256 of "<timestamp>.<raw body>">`
//!
//! The key is the secret of the channel. The receiver computes the same value, compares it in
//! constant time, and checks that `X-Mothtrap-Timestamp` is recent. Until v1.0.0, the request
//! also has the same value in `X-Rustybar-Signature`.

use hmac::{Hmac, KeyInit, Mac};
use sha2::Sha256;

pub const HEADER: &str = "X-Mothtrap-Signature";

pub fn sign(timestamp: &str, body: &str, secret: &str) -> String {
    format!(
        "sha256={}",
        hex::encode(mac(timestamp, body, secret).finalize().into_bytes())
    )
}

/// Whether the signature is the signature of the body, compared in constant time.
pub fn verify(signature: &str, timestamp: &str, body: &str, secret: &str) -> bool {
    let Some(hex_signature) = signature.strip_prefix("sha256=") else {
        return false;
    };

    hex::decode(hex_signature).is_ok_and(|bytes| mac(timestamp, body, secret).verify_slice(&bytes).is_ok())
}

fn mac(timestamp: &str, body: &str, secret: &str) -> Hmac<Sha256> {
    let mut mac = Hmac::<Sha256>::new_from_slice(secret.as_bytes()).expect("HMAC takes a key of any length");
    mac.update(timestamp.as_bytes());
    mac.update(b".");
    mac.update(body.as_bytes());

    mac
}
