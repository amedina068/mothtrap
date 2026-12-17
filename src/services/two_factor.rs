//! Time-based one-time passwords (TOTP, RFC 6238) for two-factor authentication.
//!
//! The values match the PHP app (Fortify with Google2FA): a 16-character base32 secret, 6 digits,
//! a 30-second step, HMAC-SHA1, and 8 recovery codes in the form `xxxxxxxxxx-xxxxxxxxxx`. The
//! secret and the recovery codes are stored encrypted with `APP_KEY`, in the PHP `encrypt()` form
//! (a serialized PHP string), so a row that the PHP app wrote still works.

use std::fmt::Write as _;

use hmac::{Hmac, KeyInit, Mac};
use laravel::prelude::*;
use qrcode::{Color, QrCode};
use sha1::Sha1;

/// The length of a TOTP time step, in seconds.
pub const STEP_SECONDS: i64 = 30;

/// The number of recovery codes in a set.
pub const RECOVERY_CODE_COUNT: usize = 8;

const BASE32: &[u8; 32] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZ234567";

const ALPHANUMERIC: &[u8; 62] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789";

/// A new secret: 10 random bytes as 16 base32 characters.
pub fn generate_secret() -> laravel::Result<String> {
    let mut bytes = [0_u8; 10];
    getrandom::fill(&mut bytes).context("the system random source failed")?;

    Ok(base32_encode(&bytes))
}

/// A new set of recovery codes.
pub fn generate_recovery_codes() -> laravel::Result<Vec<String>> {
    (0..RECOVERY_CODE_COUNT).map(|_| generate_recovery_code()).collect()
}

/// One recovery code, as Fortify makes it: `Str::random(10).'-'.Str::random(10)`.
pub fn generate_recovery_code() -> laravel::Result<String> {
    Ok(format!("{}-{}", random_alphanumeric(10)?, random_alphanumeric(10)?))
}

/// `length` random letters and digits, as `Str::random` makes them.
pub fn random_alphanumeric(length: usize) -> laravel::Result<String> {
    let mut output = String::with_capacity(length);
    let mut buffer = [0_u8; 64];

    while output.len() < length {
        getrandom::fill(&mut buffer).context("the system random source failed")?;

        // 248 is the largest multiple of 62 below 256, so each character is equally likely.
        for byte in buffer.iter().filter(|byte| **byte < 248) {
            if output.len() == length {
                break;
            }
            output.push(char::from(ALPHANUMERIC[usize::from(*byte) % ALPHANUMERIC.len()]));
        }
    }

    Ok(output)
}

/// The TOTP step that contains the Unix time `seconds`.
pub fn step_at(seconds: i64) -> i64 {
    seconds.div_euclid(STEP_SECONDS)
}

/// The current TOTP step. It follows the test clock (`travel`, `freeze_time`).
pub fn current_step() -> i64 {
    step_at(laravel::now().timestamp().as_second())
}

/// The 6-digit code of the secret for one step. `None` when the secret is not valid base32.
pub fn code_at(secret: &str, step: i64) -> Option<String> {
    let key = base32_decode(secret)?;
    let mut mac = Hmac::<Sha1>::new_from_slice(&key).ok()?;
    mac.update(&step.to_be_bytes());
    let digest = mac.finalize().into_bytes();

    let offset = usize::from(digest[digest.len() - 1] & 0x0f);
    let binary = (u32::from(digest[offset] & 0x7f) << 24)
        | (u32::from(digest[offset + 1]) << 16)
        | (u32::from(digest[offset + 2]) << 8)
        | u32::from(digest[offset + 3]);

    Some(format!("{:06}", binary % 1_000_000))
}

/// The step of the current step, the step before or the step after whose code is `code`. The
/// compare takes the same time for each wrong code. `None` when no step matches.
pub fn matching_step(secret: &str, code: &str, now_step: i64) -> Option<i64> {
    let code = code.trim();
    if code.len() != 6 || !code.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }

    let mut found = None;
    for step in [now_step - 1, now_step, now_step + 1] {
        let expected = code_at(secret, step)?;
        if constant_time_eq(expected.as_bytes(), code.as_bytes()) {
            found = Some(step);
        }
    }

    found
}

/// The `otpauth://` URL that an authenticator app reads from the QR code. The issuer and the
/// email are percent-encoded, as PHP `rawurlencode` does.
pub fn otpauth_url(issuer: &str, email: &str, secret: &str) -> String {
    let issuer = raw_url_encode(issuer);

    format!(
        "otpauth://totp/{issuer}:{}?secret={secret}&issuer={issuer}&algorithm=SHA1&digits=6&period=30",
        raw_url_encode(email),
    )
}

/// The QR code of `data` as an SVG with `path` elements only: a white background and one black
/// path for the dark modules, with a quiet zone of 4 modules. The SVG has no text and no script.
pub fn qr_svg(data: &str) -> laravel::Result<String> {
    const QUIET_ZONE: usize = 4;

    // `QrError` is not a `std::error::Error`, so the text carries it.
    let code = QrCode::new(data.as_bytes())
        .map_err(|error| laravel::Error::msg(format!("the QR code of the setup cannot be made: {error}")))?;
    let width = code.width();
    let size = width + 2 * QUIET_ZONE;
    let mut dark = String::new();

    for (index, color) in code.to_colors().iter().enumerate() {
        if *color == Color::Dark {
            let x = index % width + QUIET_ZONE;
            let y = index / width + QUIET_ZONE;
            // Writing to a String cannot fail.
            let _ = write!(dark, "M{x} {y}h1v1h-1z");
        }
    }

    Ok(format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="192" height="192" viewBox="0 0 {size} {size}" shape-rendering="crispEdges"><path fill="#ffffff" d="M0 0h{size}v{size}h-{size}z"/><path fill="#000000" d="{dark}"/></svg>"##
    ))
}

/// Encrypts a string with `APP_KEY` in the form of PHP `encrypt($value)`: the payload holds the
/// serialized PHP string `s:N:"...";`.
pub fn encrypt(value: &str) -> laravel::Result<String> {
    laravel::crypt::encrypt_string(&format!("s:{}:\"{value}\";", value.len()))
}

/// Decrypts a value from [`encrypt`]. It accepts only the exact form `s:N:"...";` where `N` is
/// the byte length of the text. Any other form is an error, so a broken value never counts as
/// "no secret".
pub fn decrypt(payload: &str) -> laravel::Result<String> {
    let plain = laravel::crypt::decrypt_string(payload)?;

    unserialize_string(&plain)
        .map(str::to_owned)
        .ok_or_else(|| laravel::Error::msg("the encrypted two-factor value has an unknown form"))
}

/// Encrypts a set of recovery codes as PHP `encrypt(json_encode($codes))`.
pub fn encrypt_recovery_codes(codes: &[String]) -> laravel::Result<String> {
    encrypt(&serde_json::to_string(codes)?)
}

/// Decrypts a set of recovery codes from [`encrypt_recovery_codes`].
pub fn decrypt_recovery_codes(payload: &str) -> laravel::Result<Vec<String>> {
    Ok(serde_json::from_str(&decrypt(payload)?)?)
}

/// Compares two byte strings in a time that depends only on their lengths.
pub fn constant_time_eq(left: &[u8], right: &[u8]) -> bool {
    if left.len() != right.len() {
        return false;
    }

    left.iter().zip(right).fold(0_u8, |acc, (a, b)| acc | (a ^ b)) == 0
}

fn unserialize_string(plain: &str) -> Option<&str> {
    let rest = plain.strip_prefix("s:")?;
    let (length, rest) = rest.split_once(':')?;
    let length: usize = length.parse().ok()?;
    let value = rest.strip_prefix('"')?.strip_suffix("\";")?;

    (value.len() == length).then_some(value)
}

fn raw_url_encode(value: &str) -> String {
    let mut encoded = String::with_capacity(value.len());

    for byte in value.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => encoded.push(char::from(byte)),
            // Writing to a String cannot fail.
            _ => {
                let _ = write!(encoded, "%{byte:02X}");
            }
        }
    }

    encoded
}

fn base32_encode(bytes: &[u8]) -> String {
    let mut output = String::new();
    let mut buffer: u32 = 0;
    let mut bits = 0;

    for byte in bytes {
        buffer = (buffer << 8) | u32::from(*byte);
        bits += 8;
        while bits >= 5 {
            bits -= 5;
            output.push(char::from(BASE32[((buffer >> bits) & 31) as usize]));
        }
    }
    if bits > 0 {
        output.push(char::from(BASE32[((buffer << (5 - bits)) & 31) as usize]));
    }

    output
}

fn base32_decode(text: &str) -> Option<Vec<u8>> {
    let mut output = Vec::new();
    let mut buffer: u32 = 0;
    let mut bits = 0;

    for character in text.trim_end_matches('=').bytes() {
        let value = BASE32.iter().position(|item| *item == character.to_ascii_uppercase())?;
        buffer = (buffer << 5) | value as u32;
        bits += 5;
        if bits >= 8 {
            bits -= 8;
            output.push(((buffer >> bits) & 0xff) as u8);
        }
    }

    (!output.is_empty()).then_some(output)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base32_round_trips() {
        assert_eq!(base32_encode(b"Hello!\xde\xad\xbe\xef"), "JBSWY3DPEHPK3PXP");
        assert_eq!(base32_decode("JBSWY3DPEHPK3PXP").unwrap(), b"Hello!\xde\xad\xbe\xef");
        assert!(base32_decode("not base32!").is_none());
    }

    #[test]
    fn codes_match_the_rfc_6238_vectors() {
        // The RFC 6238 SHA-1 secret "12345678901234567890" in base32.
        let secret = "GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQ";

        assert_eq!(code_at(secret, step_at(59)).unwrap(), "287082");
        assert_eq!(code_at(secret, step_at(1_111_111_109)).unwrap(), "081804");
        assert_eq!(code_at(secret, step_at(2_000_000_000)).unwrap(), "279037");
    }

    #[test]
    fn the_window_is_one_step_each_way() {
        let secret = "JBSWY3DPEHPK3PXP";
        let now = 1_000;

        for step in [now - 1, now, now + 1] {
            assert_eq!(matching_step(secret, &code_at(secret, step).unwrap(), now), Some(step));
        }
        for step in [now - 2, now + 2] {
            let code = code_at(secret, step).unwrap();
            let near = [now - 1, now, now + 1].map(|near| code_at(secret, near).unwrap());
            if !near.contains(&code) {
                assert_eq!(matching_step(secret, &code, now), None);
            }
        }
        assert_eq!(matching_step(secret, "12345", now), None);
        assert_eq!(matching_step(secret, "abcdef", now), None);
    }

    #[test]
    fn the_php_string_form_is_strict() {
        assert_eq!(unserialize_string(r#"s:3:"abc";"#), Some("abc"));
        assert_eq!(unserialize_string(r#"s:4:"abc";"#), None);
        assert_eq!(unserialize_string(r#"s:3:"abc""#), None);
        assert_eq!(unserialize_string("abc"), None);
        assert_eq!(unserialize_string("i:3;"), None);
    }

    #[test]
    fn the_url_encodes_the_issuer_and_the_email() {
        assert_eq!(
            otpauth_url("rusty bar", "a+b@example.com", "ABC"),
            "otpauth://totp/rusty%20bar:a%2Bb%40example.com?secret=ABC&issuer=rusty%20bar&algorithm=SHA1&digits=6&period=30",
        );
    }

    #[test]
    fn the_qr_code_has_paths_only() {
        let svg = qr_svg("otpauth://totp/rustybar:taylor%40example.com?secret=ABC").unwrap();

        assert!(svg.starts_with("<svg "));
        assert!(!svg.contains("<text") && !svg.contains("<script") && !svg.contains("taylor"));
        assert_eq!(svg.matches("<path").count(), 2);
    }

    #[test]
    fn recovery_codes_have_the_fortify_form() {
        let codes = generate_recovery_codes().unwrap();

        assert_eq!(codes.len(), 8);
        for code in codes {
            let (left, right) = code.split_once('-').unwrap();
            assert_eq!((left.len(), right.len()), (10, 10));
            assert!(left.chars().chain(right.chars()).all(|c| c.is_ascii_alphanumeric()));
        }
    }
}
