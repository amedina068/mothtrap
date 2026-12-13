//! The grouping of events into issues. The plan, section 2 "Grouping", gives
//! the order:
//!
//! 1. The SDK `fingerprint`. `{{ default }}` expands to the default hash.
//! 2. The exception type plus the in-app frames. Each frame gives its module
//!    or file basename and its function. Line numbers do not count. A second
//!    hash of all the frames lets an event join an issue when only the
//!    in-app flags changed.
//! 3. The exception type plus the normalized message.
//!
//! The hashes are SHA-256 as 64 lowercase hex characters. The input of each
//! hash starts with the grouping version, so a later version makes new
//! hashes and does not change the issues of version 1.

use std::sync::LazyLock;

use regex::Regex;
use sha2::{Digest, Sha256};

use crate::model::{Event, Exception, Frame, Level};
use crate::normalize::cut;

/// The grouping version that this code computes.
pub const GROUPING_VERSION: i64 = 1;

/// The values of a fingerprint that mean "the default hash".
const DEFAULT_MARKERS: [&str; 2] = ["{{ default }}", "{{default}}"];

/// The maximum length of `issues.title` and `issues.culprit`.
const MAX_TITLE_CHARS: usize = 1024;

/// The facts that the worker writes into `issues`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Grouping {
    pub fingerprint: String,
    /// The hash of all the frames. `None` for an event with a fingerprint
    /// from the SDK, or with no frames.
    pub secondary_hash: Option<String>,
    pub title: String,
    pub culprit: Option<String>,
    pub level: Level,
}

pub fn group(event: &Event) -> Grouping {
    let (default_hash, frames_hash) = default_hashes(event);
    let (fingerprint, secondary_hash) = match &event.fingerprint {
        Some(parts) if !parts.is_empty() => {
            let parts: Vec<&str> = parts
                .iter()
                .map(|part| {
                    if DEFAULT_MARKERS.contains(&part.trim()) {
                        default_hash.as_str()
                    } else {
                        part.as_str()
                    }
                })
                .collect();
            (hash("custom", &parts), None)
        }
        _ => (default_hash, frames_hash),
    };
    Grouping {
        fingerprint,
        secondary_hash,
        title: title(event),
        culprit: culprit(event),
        level: event.level,
    }
}

/// The default hash and the hash of all the frames.
fn default_hashes(event: &Event) -> (String, Option<String>) {
    let values: &[Exception] = event
        .exception
        .as_ref()
        .map(|list| list.values.as_slice())
        .unwrap_or_default();

    if let Some(last) = values.last() {
        let mut in_app = Vec::new();
        let mut all = Vec::new();
        for value in values {
            let ty = format!("type:{}", value.ty.as_deref().unwrap_or(""));
            in_app.push(ty.clone());
            all.push(ty);
            for frame in frames_of(value) {
                let part = frame_part(frame);
                if frame.in_app {
                    in_app.push(part.clone());
                }
                all.push(part);
            }
        }
        let has_in_app = in_app.iter().any(|part| part.starts_with("frame:"));
        let has_frames = all.iter().any(|part| part.starts_with("frame:"));
        let primary = if has_in_app {
            hash("exception", &in_app)
        } else {
            let message = last.value.as_deref().unwrap_or("");
            hash(
                "message",
                &[
                    last.ty.as_deref().unwrap_or(""),
                    &normalize_message(message),
                ],
            )
        };
        let secondary = has_frames.then(|| hash("frames", &all));
        return (primary, secondary);
    }

    let message = event
        .message
        .as_ref()
        .map(|m| m.message.as_deref().unwrap_or(&m.formatted))
        .unwrap_or("");
    (hash("message", &["", &normalize_message(message)]), None)
}

fn frames_of(value: &Exception) -> &[Frame] {
    value
        .stacktrace
        .as_ref()
        .map(|s| s.frames.as_slice())
        .unwrap_or_default()
}

/// The module or the file basename, and the function. No line number.
fn frame_part(frame: &Frame) -> String {
    let place = frame.module.clone().unwrap_or_else(|| {
        frame
            .filename
            .as_deref()
            .or(frame.abs_path.as_deref())
            .map(basename)
            .unwrap_or_default()
    });
    format!("frame:{place}:{}", frame.function.as_deref().unwrap_or("?"))
}

/// The last part of a path or a URL, with no query string.
fn basename(path: &str) -> String {
    let path = path.split(['?', '#']).next().unwrap_or(path);
    path.rsplit(['/', '\\']).next().unwrap_or(path).to_string()
}

fn hash<S: AsRef<str>>(kind: &str, parts: &[S]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(format!("v{GROUPING_VERSION}\n{kind}\n"));
    for part in parts {
        hasher.update(part.as_ref().as_bytes());
        hasher.update(b"\n");
    }
    hasher
        .finalize()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

#[expect(
    clippy::expect_used,
    reason = "the patterns are constants, and each grouping test compiles them"
)]
static PLACEHOLDERS: LazyLock<Vec<(Regex, &'static str)>> = LazyLock::new(|| {
    [
        (
            r"\d{4}-\d{2}-\d{2}[T ]\d{2}:\d{2}(:\d{2}(\.\d+)?)?(Z|[+-]\d{2}:?\d{2})?",
            "<date>",
        ),
        (
            r"\b[0-9a-fA-F]{8}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{12}\b",
            "<uuid>",
        ),
        (r"\b\d{1,3}(\.\d{1,3}){3}\b", "<ip>"),
        (r"\b([0-9a-fA-F]{1,4}:){2,7}[0-9a-fA-F]{1,4}\b", "<ip>"),
        (r"\b0[xX][0-9a-fA-F]+\b", "<hex>"),
        (r"\b[0-9a-fA-F]*\d[0-9a-fA-F]*[a-fA-F][0-9a-fA-F]*\b|\b[0-9a-fA-F]*[a-fA-F][0-9a-fA-F]*\d[0-9a-fA-F]*\b", "<hex>"),
        (r"\d+(\.\d+)?", "<num>"),
    ]
    .into_iter()
    .map(|(pattern, placeholder)| (Regex::new(pattern).expect("a valid pattern"), placeholder))
    .collect()
});

/// Replaces the variable parts of a message: times, UUIDs, IP addresses, hex
/// ids and numbers.
pub fn normalize_message(message: &str) -> String {
    let mut text = message.to_string();
    for (pattern, placeholder) in PLACEHOLDERS.iter() {
        if pattern.is_match(&text) {
            text = pattern.replace_all(&text, *placeholder).into_owned();
        }
    }
    text
}

/// `Type: value` for an exception, or the message.
fn title(event: &Event) -> String {
    let title = match event.exception.as_ref().and_then(|list| list.values.last()) {
        Some(value) => match (&value.ty, &value.value) {
            (Some(ty), Some(value)) => format!("{ty}: {value}"),
            (Some(ty), None) => ty.clone(),
            (None, Some(value)) => value.clone(),
            (None, None) => String::new(),
        },
        None => event
            .message
            .as_ref()
            .map(|m| m.formatted.clone())
            .unwrap_or_default(),
    };
    let title = title.lines().next().unwrap_or_default().to_string();
    if title.is_empty() {
        crate::normalize::UNLABELED.into()
    } else {
        cut(&title, MAX_TITLE_CHARS)
    }
}

/// The function of the top in-app frame, or the transaction.
fn culprit(event: &Event) -> Option<String> {
    let frames: &[Frame] = match event.exception.as_ref().and_then(|list| list.values.last()) {
        Some(value) => frames_of(value),
        None => event
            .stacktrace
            .as_ref()
            .map(|s| s.frames.as_slice())
            .unwrap_or_default(),
    };
    frames
        .iter()
        .rev()
        .find(|frame| frame.in_app)
        .and_then(|frame| {
            frame
                .function
                .clone()
                .or_else(|| frame.module.clone())
                .or_else(|| frame.filename.clone())
        })
        .or_else(|| event.transaction.clone())
        .map(|culprit| cut(&culprit, MAX_TITLE_CHARS))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Endpoint;
    use crate::model::{ExceptionList, Message, Protocol, Source, Stacktrace};

    fn frame(module: &str, function: &str, line: u64, in_app: bool) -> Frame {
        Frame {
            filename: Some(format!("/srv/app/{module}.py")),
            abs_path: None,
            module: None,
            function: Some(function.into()),
            lineno: Some(line),
            colno: None,
            in_app,
            pre_context: None,
            context_line: None,
            post_context: None,
            vars: None,
        }
    }

    fn event(ty: &str, value: &str, frames: Vec<Frame>) -> Event {
        Event {
            event_id: "5a4b3c2d-1e0f-4a9b-8c7d-6e5f4a3b2c1d".into(),
            timestamp: "2026-12-11T10:20:00.512000Z".into(),
            received_at: "2026-12-11T10:20:00.700000Z".into(),
            platform: "python".into(),
            level: Level::Error,
            logger: None,
            transaction: Some("/orders/{id}".into()),
            server_name: None,
            release: None,
            dist: None,
            environment: None,
            message: None,
            exception: Some(ExceptionList {
                values: vec![Exception {
                    ty: Some(ty.into()),
                    value: Some(value.into()),
                    module: None,
                    mechanism: None,
                    stacktrace: (!frames.is_empty()).then(|| Stacktrace { frames }),
                }],
            }),
            stacktrace: None,
            breadcrumbs: None,
            user: None,
            request: None,
            contexts: None,
            tags: None,
            extra: None,
            fingerprint: None,
            sdk: None,
            modules: None,
            source: Source {
                protocol: Protocol::Sentry,
                endpoint: Endpoint::Envelope,
            },
        }
    }

    #[test]
    fn line_numbers_do_not_change_the_fingerprint() {
        let a = group(&event(
            "KeyError",
            "x",
            vec![frame("views", "refund", 10, true)],
        ));
        let b = group(&event(
            "KeyError",
            "y",
            vec![frame("views", "refund", 99, true)],
        ));
        assert_eq!(a.fingerprint, b.fingerprint);
        assert_eq!(a.fingerprint.len(), 64);
    }

    #[test]
    fn a_different_in_app_function_is_a_different_issue() {
        let a = group(&event(
            "KeyError",
            "x",
            vec![frame("views", "refund", 10, true)],
        ));
        let b = group(&event(
            "KeyError",
            "x",
            vec![frame("views", "charge", 10, true)],
        ));
        assert_ne!(a.fingerprint, b.fingerprint);
    }

    #[test]
    fn library_frames_do_not_count_but_the_secondary_hash_has_them() {
        let a = group(&event(
            "KeyError",
            "x",
            vec![
                frame("lib", "one", 1, false),
                frame("views", "refund", 10, true),
            ],
        ));
        let b = group(&event(
            "KeyError",
            "x",
            vec![
                frame("lib", "two", 1, false),
                frame("views", "refund", 10, true),
            ],
        ));
        assert_eq!(a.fingerprint, b.fingerprint);
        assert_ne!(a.secondary_hash, b.secondary_hash);

        // The same frames with other in-app flags: other fingerprint, same
        // secondary hash.
        let c = group(&event(
            "KeyError",
            "x",
            vec![
                frame("lib", "one", 1, true),
                frame("views", "refund", 10, true),
            ],
        ));
        assert_ne!(a.fingerprint, c.fingerprint);
        assert_eq!(a.secondary_hash, c.secondary_hash);
    }

    #[test]
    fn with_no_in_app_frame_the_message_is_normalized() {
        let a = group(&event(
            "TimeoutError",
            "Request 1042 to 10.0.0.1 timed out at 2026-12-11T10:00:00Z",
            vec![],
        ));
        let b = group(&event(
            "TimeoutError",
            "Request 77 to 10.0.0.9 timed out at 2026-12-12T11:30:00Z",
            vec![],
        ));
        let c = group(&event("TimeoutError", "Connection refused", vec![]));
        assert_eq!(a.fingerprint, b.fingerprint);
        assert_ne!(a.fingerprint, c.fingerprint);
        assert!(a.secondary_hash.is_none());
    }

    #[test]
    fn normalize_message_replaces_the_variable_parts() {
        assert_eq!(
            normalize_message(
                "User 42 id 7c9e6679-7425-44de-944b-e07fc1f90ae7 at 0x1f ip 192.168.0.1 hash deadbeef01"
            ),
            "User <num> id <uuid> at <hex> ip <ip> hash <hex>"
        );
    }

    #[test]
    fn a_custom_fingerprint_wins_and_default_expands() {
        let mut a = event("E", "x", vec![frame("views", "a", 1, true)]);
        let mut b = event("E", "x", vec![frame("views", "b", 1, true)]);
        a.fingerprint = Some(vec!["checkout".into()]);
        b.fingerprint = Some(vec!["checkout".into()]);
        assert_eq!(group(&a).fingerprint, group(&b).fingerprint);
        assert!(group(&a).secondary_hash.is_none());

        a.fingerprint = Some(vec!["{{ default }}".into(), "x".into()]);
        b.fingerprint = Some(vec!["{{ default }}".into(), "x".into()]);
        assert_ne!(group(&a).fingerprint, group(&b).fingerprint);
    }

    #[test]
    fn title_and_culprit() {
        let grouping = group(&event(
            "KeyError",
            "'stripe'",
            vec![
                frame("views", "refund", 1, true),
                frame("lib", "get", 2, false),
            ],
        ));
        assert_eq!(grouping.title, "KeyError: 'stripe'");
        assert_eq!(grouping.culprit.as_deref(), Some("refund"));

        let mut message = event("E", "x", vec![]);
        message.exception = None;
        message.message = Some(Message {
            formatted: "Disk full".into(),
            message: None,
            params: None,
        });
        let grouping = group(&message);
        assert_eq!(grouping.title, "Disk full");
        assert_eq!(grouping.culprit.as_deref(), Some("/orders/{id}"));
    }
}
