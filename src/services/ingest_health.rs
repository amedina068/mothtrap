//! The health of the ingest and the size of its spool, as `IngestHealth` in the PHP app.
//!
//! The ingest runs in the server process of this app and answers `GET /healthz`. A command runs in
//! another process, so it calls the health URL over HTTP. `RUSTYBAR_INGEST_HEALTH_URL` changes the
//! URL, and `RUSTYBAR_INGEST=false` turns the check off when another container runs the ingest.

use std::path::Path;

use laravel::http::client;
use laravel::prelude::*;
use serde_json::{Map, Value, json};

use crate::config::rustybar::Rustybar;
use crate::ingest::config::IngestConfig;

/// The spool is near its limit at this part of the limit.
pub const SPOOL_WARN_RATIO: f64 = 0.8;

pub fn enabled() -> bool {
    laravel::config().section::<Rustybar>().ingest_enabled
}

/// `RUSTYBAR_INGEST_HEALTH_URL`, else `/healthz` of the server of this app.
pub fn url() -> String {
    let config = laravel::config();

    if let Some(url) = config
        .section::<Rustybar>()
        .ingest_health_url
        .as_deref()
        .map(str::trim)
        .filter(|url| !url.is_empty())
    {
        return url.to_owned();
    }

    let host = match config.server.host.as_str() {
        "" | "0.0.0.0" | "::" => "127.0.0.1",
        host => host,
    };

    format!("http://{host}:{}/healthz", config.server.port)
}

/// Calls the health URL. `{enabled, url, reachable, status, version, database, details, error}`.
pub async fn check() -> Value {
    let url = url();
    let mut result = json!({
        "enabled": enabled(),
        "url": url,
        "reachable": false,
        "status": "off",
        "version": null,
        "database": null,
        "details": [],
        "error": null,
    });

    if !enabled() {
        return result;
    }

    let response = match client::get(&url)
        .header("accept", "application/json")
        .timeout(2.seconds())
        .await
    {
        Ok(response) => response,
        Err(error) => {
            result["status"] = json!("unreachable");
            result["error"] = json!(first_line(&error.to_string()));

            return result;
        }
    };

    let mut body = match response.json::<Value>() {
        Ok(Value::Object(body)) => body,
        _ => Map::new(),
    };
    let status = body.get("status").and_then(Value::as_str).map(str::to_owned);
    let successful = response.successful();

    result["reachable"] = json!(true);
    result["status"] = json!(match (&status, successful) {
        (Some(status), true) if status == "ok" => "ok".to_owned(),
        (Some(status), _) => status.clone(),
        (None, _) => "fail".to_owned(),
    });
    result["version"] = body
        .get("version")
        .filter(|version| version.is_string())
        .cloned()
        .unwrap_or(Value::Null);
    result["database"] = body
        .get("database")
        .filter(|database| database.is_object())
        .cloned()
        .unwrap_or(Value::Null);

    for key in ["status", "version", "database"] {
        body.shift_remove(key);
    }

    result["details"] = if body.is_empty() {
        json!([])
    } else {
        Value::Object(body)
    };
    result["error"] = if successful {
        Value::Null
    } else {
        json!(format!("HTTP {}", response.status().as_u16()))
    };

    result
}

/// The size of the spool. Only the segment files count, as in the ingest.
/// `{path, exists, writable, bytes, files, limit_bytes, used_ratio}`.
pub fn spool() -> Value {
    let (path, limit) = spool_settings();
    let exists = path.is_dir();
    let (bytes, files) = if exists { size(&path) } else { (0, 0) };
    let ratio = (bytes as f64 / limit as f64 * 10_000.0).round() / 10_000.0;

    json!({
        "path": path.to_string_lossy(),
        "exists": exists,
        "writable": exists && is_writable(&path),
        "bytes": bytes,
        "files": files,
        "limit_bytes": limit,
        "used_ratio": ratio,
    })
}

/// The spool folder and its limit in bytes, from the variables of the ingest.
pub fn spool_settings() -> (std::path::PathBuf, u64) {
    let config = laravel::config();
    let ingest = config.section::<IngestConfig>();

    match ingest.settings(&config.app.base_path) {
        Ok(settings) => (settings.spool_dir, settings.spool_max_bytes.max(1)),
        Err(_) => (
            config.app.base_path.join(crate::ingest::config::DEFAULT_SPOOL_DIR),
            crate::ingest::config::DEFAULT_SPOOL_MAX_MB * 1024 * 1024,
        ),
    }
}

fn size(path: &Path) -> (u64, u64) {
    let Ok(entries) = std::fs::read_dir(path) else {
        return (0, 0);
    };
    let mut bytes = 0;
    let mut files = 0;

    for entry in entries.flatten() {
        let name = entry.file_name();
        let name = name.to_string_lossy();
        let segment = name
            .strip_prefix("segment-")
            .and_then(|rest| rest.strip_suffix(".log"))
            .is_some_and(|digits| !digits.is_empty() && digits.bytes().all(|byte| byte.is_ascii_digit()));

        if let (true, Ok(metadata)) = (segment, entry.metadata())
            && metadata.is_file()
        {
            bytes += metadata.len();
            files += 1;
        }
    }

    (bytes, files)
}

/// True when this process can create a file in the folder.
pub fn is_writable(path: &Path) -> bool {
    let probe = path.join(format!(".rustybar-write-check-{}", std::process::id()));

    match std::fs::File::create(&probe) {
        Ok(_) => {
            let _ = std::fs::remove_file(&probe);
            true
        }
        Err(_) => false,
    }
}

fn first_line(text: &str) -> String {
    text.lines().next().unwrap_or_default().to_owned()
}
