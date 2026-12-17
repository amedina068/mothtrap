//! The HMAC signatures with `APP_KEY` and the constant-time compare of secrets.
//!
//! The PHP app signed with `hash_hmac('sha256', $value, config('app.key'))`, so most signatures
//! use the key text as `APP_KEY` sets it, with its `base64:` prefix. The password reset tokens use
//! the decoded encryption key, as the Laravel password broker does. Each signature keeps its
//! form, so a link or a cursor of the PHP app still works.

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use hmac::{Hmac, KeyInit, Mac};
use sha2::Sha256;
use subtle::ConstantTimeEq;

/// The `APP_KEY` text, for example `base64:...`, or an empty text when it is not set.
pub fn app_key() -> String {
    laravel::config().app.key.clone().unwrap_or_default()
}

/// The bytes of the encryption key: the decoded value of a `base64:` key, else the key text.
pub fn app_key_bytes() -> Vec<u8> {
    decode_key(&app_key())
}

fn decode_key(key: &str) -> Vec<u8> {
    match key.strip_prefix("base64:") {
        Some(encoded) => STANDARD.decode(encoded).unwrap_or_else(|_| key.as_bytes().to_vec()),
        None => key.as_bytes().to_vec(),
    }
}

/// The HMAC-SHA256 of the message with the key, as lower-case hex.
pub fn hmac_sha256_hex(key: &[u8], message: &[u8]) -> String {
    let mut mac = Hmac::<Sha256>::new_from_slice(key).expect("HMAC takes a key of any length");
    mac.update(message);

    hex::encode(mac.finalize().into_bytes())
}

/// Compares two byte strings in a time that depends only on their lengths.
pub fn constant_time_eq(left: &[u8], right: &[u8]) -> bool {
    left.ct_eq(right).into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_compare_is_exact() {
        assert!(constant_time_eq(b"abc", b"abc"));
        assert!(!constant_time_eq(b"abc", b"abd"));
        assert!(!constant_time_eq(b"abc", b"abcd"));
        assert!(constant_time_eq(b"", b""));
    }

    #[test]
    fn the_hmac_is_the_hmac_of_php() {
        // hash_hmac('sha256', 'The quick brown fox jumps over the lazy dog', 'key')
        assert_eq!(
            hmac_sha256_hex(b"key", b"The quick brown fox jumps over the lazy dog"),
            "f7bc83f430538424b13298e6aa6fb143ef4d59a14946175997479dbc2d1a3cd8"
        );
    }

    #[test]
    fn a_base64_key_decodes_and_another_key_stays_text() {
        assert_eq!(decode_key("base64:YWJj"), b"abc");
        assert_eq!(decode_key("plain-key"), b"plain-key");
        assert_eq!(decode_key("base64:!!"), b"base64:!!");
    }
}
