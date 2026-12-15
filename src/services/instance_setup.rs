//! The first-run state of a self-hosted instance.
//!
//! An instance needs setup while the users table has no rows. The setup token is the first 32 hex
//! characters of `HMAC-SHA256("rustybar-setup|" + nonce)` with `APP_KEY` as the key, as in the PHP
//! app. The nonce is in a file with mode 600 (`Rustybar::setup_nonce_path`).
//! `rustybar:setup-url --rotate` writes a new nonce, so each old setup URL stops working.

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

use hmac::{Hmac, KeyInit, Mac};
use laravel::prelude::*;
use sha2::Sha256;

use crate::config::rustybar::Rustybar;
use crate::models::User;
use crate::services::random;

pub async fn is_needed() -> laravel::Result<bool> {
    Ok(!User::query().exists().await?)
}

pub fn token() -> laravel::Result<String> {
    let key = laravel::config().app.key.clone().unwrap_or_default();
    let mut mac = Hmac::<Sha256>::new_from_slice(key.as_bytes()).expect("HMAC takes a key of any length");

    mac.update(format!("rustybar-setup|{}", nonce()?).as_bytes());

    let mut token = ::hex::encode(mac.finalize().into_bytes());
    token.truncate(32);

    Ok(token)
}

/// Whether `token` is the setup token. The compare takes the same time for each wrong token.
pub fn token_matches(candidate: &str) -> laravel::Result<bool> {
    let expected = token()?;

    if expected.len() != candidate.len() {
        return Ok(false);
    }

    let difference = expected
        .bytes()
        .zip(candidate.bytes())
        .fold(0, |acc, (a, b)| acc | (a ^ b));

    Ok(difference == 0)
}

pub fn url() -> laravel::Result<String> {
    let app_url = laravel::config().app.url.trim_end_matches('/').to_owned();

    Ok(format!("{app_url}/setup?token={}", token()?))
}

/// Writes a new nonce. Each old setup URL stops working.
pub fn rotate() -> laravel::Result<String> {
    let path = nonce_path();
    let nonce = random::hex(16)?;
    let temporary = write_temporary(&path, &nonce)?;

    fs::rename(&temporary, &path)
        .with_context(|| format!("rustybar cannot write the setup token file {}", path.display()))?;

    Ok(nonce)
}

fn nonce_path() -> PathBuf {
    laravel::config().section::<Rustybar>().setup_nonce_path()
}

/// The current nonce. The first read makes one. When two processes make the first nonce at the
/// same time, both keep the nonce that reached the file first.
fn nonce() -> laravel::Result<String> {
    let path = nonce_path();

    if let Some(nonce) = read(&path) {
        return Ok(nonce);
    }

    let temporary = write_temporary(&path, &random::hex(16)?)?;
    let _ = fs::hard_link(&temporary, &path);
    let _ = fs::remove_file(&temporary);

    read(&path)
        .ok_or_else(|| laravel::Error::msg(format!("rustybar cannot read the setup token file {}", path.display())))
}

fn read(path: &Path) -> Option<String> {
    let nonce = fs::read_to_string(path).ok()?.trim().to_owned();

    (!nonce.is_empty()).then_some(nonce)
}

fn write_temporary(path: &Path, nonce: &str) -> laravel::Result<PathBuf> {
    let folder = path.parent().unwrap_or(Path::new("."));

    create_private_folder(folder).with_context(|| {
        format!(
            "rustybar cannot create the folder {} for the setup token",
            folder.display()
        )
    })?;

    let temporary = path.with_extension(format!("{}.tmp", random::hex(4)?));
    let mut file = private_file(&temporary)
        .with_context(|| format!("rustybar cannot write the setup token file {}", path.display()))?;

    writeln!(file, "{nonce}")
        .with_context(|| format!("rustybar cannot write the setup token file {}", path.display()))?;

    Ok(temporary)
}

#[cfg(unix)]
fn create_private_folder(folder: &Path) -> std::io::Result<()> {
    use std::os::unix::fs::DirBuilderExt;

    fs::DirBuilder::new().recursive(true).mode(0o700).create(folder)
}

#[cfg(not(unix))]
fn create_private_folder(folder: &Path) -> std::io::Result<()> {
    fs::create_dir_all(folder)
}

#[cfg(unix)]
fn private_file(path: &Path) -> std::io::Result<fs::File> {
    use std::os::unix::fs::OpenOptionsExt;

    fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(path)
}

#[cfg(not(unix))]
fn private_file(path: &Path) -> std::io::Result<fs::File> {
    fs::OpenOptions::new().write(true).create_new(true).open(path)
}
