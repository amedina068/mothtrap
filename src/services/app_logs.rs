//! The reader of the log files of the app for the MCP `read-recent-errors` tool: the newest log
//! file, its end, and its entries in the PHP and the JSON formats.

use std::path::{Path, PathBuf};

use laravel::prelude::*;
use serde_json::Value;

/// The bytes at the end of a log file that `read-recent-errors` reads.
pub const TAIL_BYTES: u64 = 2_000_000;

/// The newest `*.log` file of `storage/logs` whose name does not start with `skip`, for example
/// the audit log.
#[expect(
    clippy::case_sensitive_file_extension_comparisons,
    reason = "the logs of the app end in lowercase `.log`, and the match stays as in the PHP app"
)]
pub fn newest_log(skip: &str) -> Option<PathBuf> {
    let folder = laravel::config().app.base_path.join("storage/logs");

    std::fs::read_dir(folder)
        .ok()?
        .flatten()
        .filter(|entry| {
            let name = entry.file_name().to_string_lossy().into_owned();

            name.ends_with(".log") && !name.starts_with(skip)
        })
        .filter_map(|entry| Some((entry.metadata().ok()?.modified().ok()?, entry.path())))
        .max_by_key(|(modified, _)| *modified)
        .map(|(_, path)| path)
}

/// The last `TAIL_BYTES` of the file, as text.
pub fn tail(file: &Path) -> laravel::Result<String> {
    use std::io::{Read as _, Seek as _, SeekFrom};

    let context = || format!("the log file {} cannot be read", file.display());
    let mut handle = std::fs::File::open(file).with_context(context)?;
    let size = handle.metadata().with_context(context)?.len();
    handle
        .seek(SeekFrom::Start(size.saturating_sub(TAIL_BYTES)))
        .with_context(context)?;

    let mut bytes = Vec::new();
    handle.read_to_end(&mut bytes).with_context(context)?;

    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

/// One entry of a log file.
pub struct LogEntry {
    pub time: String,
    pub level: String,
    pub message: String,
    pub context: String,
}

/// The entries of a log: the lines of the PHP format (`[time] env.LEVEL: message`, with the
/// lines after it as the context), and the JSON lines of the Rust app.
pub fn log_entries(content: &str) -> Vec<LogEntry> {
    let mut entries: Vec<LogEntry> = Vec::new();
    let mut context: Vec<&str> = Vec::new();

    let flush = |entries: &mut Vec<LogEntry>, context: &mut Vec<&str>| {
        if let Some(last) = entries.last_mut()
            && last.context.is_empty()
        {
            last.context = context.iter().take(8).copied().collect::<Vec<_>>().join("\n");
        }
        context.clear();
    };

    for line in content.lines() {
        if let Some(entry) = json_entry(line).or_else(|| php_entry(line)) {
            flush(&mut entries, &mut context);
            entries.push(entry);
        } else if !entries.is_empty() {
            context.push(line);
        }
    }

    flush(&mut entries, &mut context);

    entries
}

fn php_entry(line: &str) -> Option<LogEntry> {
    let rest = line.strip_prefix('[')?;
    let (time, rest) = rest.split_once("] ")?;

    if time.len() < 19 || !time.as_bytes()[..4].iter().all(u8::is_ascii_digit) {
        return None;
    }

    let (channel_level, message) = rest.split_once(": ")?;
    let (_, level) = channel_level.rsplit_once('.')?;

    if level.is_empty() || !level.bytes().all(|byte| byte.is_ascii_uppercase()) {
        return None;
    }

    Some(LogEntry {
        time: time.to_owned(),
        level: level.to_owned(),
        message: message.chars().take(1000).collect(),
        context: String::new(),
    })
}

fn json_entry(line: &str) -> Option<LogEntry> {
    let Value::Object(mut entry) = serde_json::from_str::<Value>(line.trim()).ok()? else {
        return None;
    };
    let time = entry.remove("time")?.as_str()?.to_owned();
    let level = entry.remove("level")?.as_str()?.to_uppercase();
    let message = entry
        .remove("message")
        .and_then(|message| message.as_str().map(str::to_owned))
        .unwrap_or_default();
    entry.remove("target");

    Some(LogEntry {
        time,
        level: if level == "WARN" { "WARNING".to_owned() } else { level },
        message: message.chars().take(1000).collect(),
        context: if entry.is_empty() {
            String::new()
        } else {
            Value::Object(entry).to_string()
        },
    })
}

#[cfg(test)]
mod tests {
    use super::log_entries;

    #[test]
    fn both_log_formats_are_read() {
        let entries = log_entries(
            "[2026-12-14 10:00:00] testing.ERROR: Webhook failed\n#0 trace\n{\"time\":\"2026-12-14T10:00:01Z\",\"level\":\"warn\",\"message\":\"Slow\",\"target\":\"app\"}\n",
        );

        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].level, "ERROR");
        assert_eq!(entries[0].context, "#0 trace");
        assert_eq!(entries[1].level, "WARNING");
    }
}
