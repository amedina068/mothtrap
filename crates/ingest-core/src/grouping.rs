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
//!
//! PHP 8.4 and later put the place of a closure into its name, for example
//! `{closure:App\Svc::call():9}` or `{closure:/srv/app/routes/web.php:13}`.
//! The hashes read each `{closure:…}` as `{closure}`, the name of PHP 8.3, so
//! a line, a folder or a PHP upgrade does not make a new issue. v0.3.3 and
//! older hashed the names as they came. `Grouping::legacy` has those hashes,
//! and the worker uses them to find the issues of v0.3.3.
//!
//! rollbar-php names each frame with the function that its line calls. The
//! Mothtrap SDKs name each frame with the function that holds its line. So
//! the same PHP error has two fingerprints during the move from rollbar-php to
//! a Mothtrap SDK. `Grouping::bridge` has the hashes of the other naming form,
//! and the worker uses them to find the issue of the other SDK
//! (`docs/ingest-v1.md`, section 14).

use std::borrow::Cow;
use std::sync::LazyLock;

use regex::Regex;
use sha2::{Digest, Sha256};

use crate::model::{Event, Exception, Frame, Level, Protocol};
use crate::normalize::cut_owned;
use crate::normalize::rollbar::is_rollbar_php;

/// The grouping version that this code computes.
pub const GROUPING_VERSION: i64 = 1;

/// The values of a fingerprint that mean "the default hash".
const DEFAULT_MARKERS: [&str; 2] = ["{{ default }}", "{{default}}"];

/// The maximum length of `issues.title` and `issues.culprit`.
const MAX_TITLE_CHARS: usize = 1024;

/// The facts that the worker writes into `issues`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Grouping {
    /// The hash that finds the issue: `issues.fingerprint`.
    pub fingerprint: String,
    /// The hash of all the frames. `None` for an event with a fingerprint
    /// from the SDK, or with no frames.
    pub secondary_hash: Option<String>,
    /// `issues.title`: `Type: value` of the last exception, or the message.
    pub title: String,
    /// `issues.culprit`: the newest in-app frame, or the transaction.
    pub culprit: Option<String>,
    /// The level of the event.
    pub level: Level,
    /// The hashes of v0.3.3, which read the closure names of PHP 8.4 as they came. `None` when
    /// they are the same as the hashes above, for example when no frame has a PHP 8.4 closure
    /// name.
    pub legacy: Option<Legacy>,
    /// The hashes of the other naming form of PHP frames, for the move from rollbar-php to a
    /// Mothtrap SDK. `None` when the bridge does not apply or when the hashes are the same.
    pub bridge: Option<Bridge>,
}

/// The fingerprint and the secondary hash that v0.3.3 computed for the same event.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Legacy {
    /// The fingerprint of v0.3.3.
    pub fingerprint: String,
    /// The secondary hash of v0.3.3.
    pub secondary_hash: Option<String>,
}

/// The fingerprint and the secondary hash of the same event in the other naming form of PHP
/// frames (`docs/ingest-v1.md`, section 14).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Bridge {
    /// The fingerprint in the other naming form.
    pub fingerprint: String,
    /// The secondary hash in the other naming form.
    pub secondary_hash: Option<String>,
    /// The naming form of these hashes.
    pub form: BridgeForm,
}

/// The naming form of the bridge hashes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BridgeForm {
    /// The event came from a Mothtrap SDK. The hashes read the names as rollbar-php sends them.
    /// The worker writes the fingerprint of the event on the issue that these hashes find.
    RollbarPhp,
    /// The event came from rollbar-php. The hashes read the names as a Mothtrap SDK sends them.
    /// The issue that these hashes find keeps its fingerprint.
    Mothtrap,
}

/// How a hash reads the function name of a frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Names {
    /// Each `{closure:…}` is `{closure}`.
    Plain,
    /// The names as they came, as v0.3.3 read them.
    Raw,
    /// Each frame gets the name of the next newer frame, the function that its line calls, as
    /// rollbar-php sends it. The newest frame has no name. Each `{closure:…}` is `{closure}`.
    Called,
    /// Each frame gets the name of the next older frame, the function that holds its line, as a
    /// Mothtrap SDK sends it. The oldest frame has no name. Each `{closure:…}` is `{closure}`.
    Holding,
}

/// The start of a PHP 8.4 closure name.
const CLOSURE_PREFIX: &str = "{closure:";

/// The name of a PHP closure before PHP 8.4.
const CLOSURE: &str = "{closure}";

/// Computes the hashes, the title and the culprit of an event. The rules
/// are at the top of this module.
pub fn group(event: &Event) -> Grouping {
    let (fingerprint, secondary_hash) = hashes(event, Names::Plain);
    let legacy = has_closure_names(event)
        .then(|| hashes(event, Names::Raw))
        .filter(|(old, old_secondary)| *old != fingerprint || *old_secondary != secondary_hash)
        .map(|(fingerprint, secondary_hash)| Legacy {
            fingerprint,
            secondary_hash,
        });
    let bridge =
        bridge(event).filter(|other| other.fingerprint != fingerprint || other.secondary_hash != secondary_hash);
    Grouping {
        fingerprint,
        secondary_hash,
        title: title(event),
        culprit: culprit(event),
        level: event.level,
        legacy,
        bridge,
    }
}

/// The bridge hashes of a PHP event from rollbar-php or from a Mothtrap SDK. An event with a
/// fingerprint from the SDK gets none: the SDK sends the same strings in both forms.
fn bridge(event: &Event) -> Option<Bridge> {
    if event.platform != "php" || event.fingerprint.as_ref().is_some_and(|parts| !parts.is_empty()) {
        return None;
    }
    if is_rollbar_php(event) {
        let (fingerprint, secondary_hash) = default_hashes(event, Names::Holding);
        return Some(Bridge {
            fingerprint,
            secondary_hash,
            form: BridgeForm::Mothtrap,
        });
    }
    if event.source.protocol != Protocol::Rustybar {
        return None;
    }
    let (fingerprint, secondary_hash) = match &event.exception {
        Some(list) if !list.values.is_empty() => default_hashes(event, Names::Called),
        // rollbar-php hashes the formatted message. A Mothtrap SDK also sends the template, and
        // the hash reads the template first.
        _ => {
            let formatted = event.message.as_ref().map_or("", |m| m.formatted.as_str());
            (hash("message", ["", normalize_message(formatted).as_str()]), None)
        }
    };
    Some(Bridge {
        fingerprint,
        secondary_hash,
        form: BridgeForm::RollbarPhp,
    })
}

/// True when a frame of an exception has a PHP 8.4 closure name.
fn has_closure_names(event: &Event) -> bool {
    event
        .exception
        .iter()
        .flat_map(|list| &list.values)
        .flat_map(frames_of)
        .any(|frame| {
            frame
                .function
                .as_deref()
                .is_some_and(|name| name.contains(CLOSURE_PREFIX))
        })
}

/// The fingerprint and the secondary hash.
fn hashes(event: &Event, names: Names) -> (String, Option<String>) {
    let (default_hash, frames_hash) = default_hashes(event, names);
    match &event.fingerprint {
        Some(parts) if !parts.is_empty() => {
            let parts = parts.iter().map(|part| {
                if DEFAULT_MARKERS.contains(&part.trim()) {
                    default_hash.as_str()
                } else {
                    part.as_str()
                }
            });
            (hash("custom", parts), None)
        }
        _ => (default_hash, frames_hash),
    }
}

/// The default hash and the hash of all the frames.
fn default_hashes(event: &Event, names: Names) -> (String, Option<String>) {
    let values: &[Exception] = event
        .exception
        .as_ref()
        .map(|list| list.values.as_slice())
        .unwrap_or_default();

    if let Some(last) = values.last() {
        // Each part of the hash of all the frames, and true when the part is also a part of the
        // in-app hash. A type is a part of both.
        let mut parts: Vec<(String, bool)> = Vec::new();
        let mut has_in_app = false;
        let mut has_frames = false;
        for value in values {
            parts.push((format!("type:{}", value.ty.as_deref().unwrap_or("")), true));
            let frames = frames_of(value);
            for (index, frame) in frames.iter().enumerate() {
                has_frames = true;
                has_in_app |= frame.in_app;
                let function = match names {
                    Names::Plain | Names::Raw => frame.function.as_deref(),
                    Names::Called => frames.get(index + 1).and_then(|newer| newer.function.as_deref()),
                    Names::Holding => index
                        .checked_sub(1)
                        .and_then(|older| frames.get(older))
                        .and_then(|older| older.function.as_deref()),
                };
                parts.push((frame_part(frame, function, names), frame.in_app));
            }
        }
        let all = parts.iter().map(|(part, _)| part.as_str());
        let in_app = parts
            .iter()
            .filter(|(_, in_app)| *in_app)
            .map(|(part, _)| part.as_str());
        let primary = if has_in_app {
            hash("exception", in_app)
        } else {
            let message = last.value.as_deref().unwrap_or("");
            hash(
                "message",
                [last.ty.as_deref().unwrap_or(""), normalize_message(message).as_str()],
            )
        };
        let secondary = has_frames.then(|| hash("frames", all));
        return (primary, secondary);
    }

    let message = event
        .message
        .as_ref()
        .map(|m| m.message.as_deref().unwrap_or(&m.formatted))
        .unwrap_or("");
    (hash("message", ["", normalize_message(message).as_str()]), None)
}

fn frames_of(value: &Exception) -> &[Frame] {
    value
        .stacktrace
        .as_ref()
        .map(|s| s.frames.as_slice())
        .unwrap_or_default()
}

/// The module or the file basename, and the function. No line number.
fn frame_part(frame: &Frame, function: Option<&str>, names: Names) -> String {
    let place = frame.module.as_deref().unwrap_or_else(|| {
        frame
            .filename
            .as_deref()
            .or(frame.abs_path.as_deref())
            .map(basename)
            .unwrap_or_default()
    });
    let function = function.unwrap_or("?");
    let function = match names {
        Names::Raw => Cow::Borrowed(function),
        Names::Plain | Names::Called | Names::Holding => plain_closures(function),
    };
    format!("frame:{place}:{function}")
}

/// The name with each PHP 8.4 closure name `{closure:…}` as `{closure}`. A nested name, for
/// example `{closure:{closure:Pipeline::carry():194}:195}`, is one `{closure}`. A name that the
/// ingest cut has no closing brace: its closure name runs to the end.
pub fn plain_closures(name: &str) -> Cow<'_, str> {
    if !name.contains(CLOSURE_PREFIX) {
        return Cow::Borrowed(name);
    }
    let mut plain = String::with_capacity(name.len());
    let mut rest = name;
    while let Some(start) = rest.find(CLOSURE_PREFIX) {
        plain.push_str(&rest[..start]);
        plain.push_str(CLOSURE);
        let mut depth = 0_usize;
        let mut end = rest.len();
        for (index, byte) in rest.bytes().enumerate().skip(start) {
            match byte {
                b'{' => depth += 1,
                b'}' => {
                    depth -= 1;
                    if depth == 0 {
                        end = index + 1;
                        break;
                    }
                }
                _ => {}
            }
        }
        rest = &rest[end..];
    }
    plain.push_str(rest);
    Cow::Owned(plain)
}

/// The last part of a path or a URL, with no query string.
fn basename(path: &str) -> &str {
    let path = path.split(['?', '#']).next().unwrap_or(path);
    path.rsplit(['/', '\\']).next().unwrap_or(path)
}

/// The SHA-256 of the grouping version, the kind and each part, each one
/// followed by a newline, as 64 lowercase hex characters.
fn hash<'a>(kind: &str, parts: impl IntoIterator<Item = &'a str>) -> String {
    let mut hasher = Sha256::new();
    hasher.update(b"v");
    hasher.update(GROUPING_VERSION.to_string().as_bytes());
    hasher.update(b"\n");
    hasher.update(kind.as_bytes());
    hasher.update(b"\n");
    for part in parts {
        hasher.update(part.as_bytes());
        hasher.update(b"\n");
    }
    lower_hex(&hasher.finalize())
}

/// The bytes as lowercase hex.
fn lower_hex(bytes: &[u8]) -> String {
    let mut hex = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        for nibble in [byte >> 4, byte & 0x0f] {
            hex.extend(char::from_digit(u32::from(nibble), 16));
        }
    }
    hex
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
        (
            r"\b[0-9a-fA-F]*\d[0-9a-fA-F]*[a-fA-F][0-9a-fA-F]*\b|\b[0-9a-fA-F]*[a-fA-F][0-9a-fA-F]*\d[0-9a-fA-F]*\b",
            "<hex>",
        ),
        (r"\d+(\.\d+)?", "<num>"),
    ]
    .into_iter()
    .map(|(pattern, placeholder)| (Regex::new(pattern).expect("a valid pattern"), placeholder))
    .collect()
});

/// Replaces the variable parts of a message: times, UUIDs, IP addresses, hex
/// ids and numbers.
pub fn normalize_message(message: &str) -> String {
    let mut text = message.to_owned();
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
        None => event.message.as_ref().map(|m| m.formatted.clone()).unwrap_or_default(),
    };
    let title = title.lines().next().unwrap_or_default().to_owned();
    if title.is_empty() {
        crate::normalize::UNLABELED.into()
    } else {
        cut_owned(title, MAX_TITLE_CHARS)
    }
}

/// The function, else the module, else the file of the newest in-app frame. Else the transaction.
pub fn culprit(event: &Event) -> Option<String> {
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
                .as_deref()
                .map(|function| short_closure_paths(function, project_root(frames)))
                .or_else(|| frame.module.clone())
                .or_else(|| frame.filename.clone())
        })
        .or_else(|| event.transaction.clone())
        .map(|culprit| cut_owned(culprit, MAX_TITLE_CHARS))
}

/// The project folder, with its last slash: the part of `abs_path` before the relative
/// `filename`. The Rollbar input makes `filename` relative to `server.root`, and sentry-php
/// sends it relative to the project.
fn project_root(frames: &[Frame]) -> Option<&str> {
    frames.iter().find_map(|frame| {
        let (Some(abs_path), Some(filename)) = (frame.abs_path.as_deref(), frame.filename.as_deref()) else {
            return None;
        };
        let root = abs_path.strip_suffix(filename)?;
        (filename != abs_path && (root.ends_with('/') || root.ends_with('\\'))).then_some(root)
    })
}

#[expect(
    clippy::expect_used,
    reason = "the pattern is a constant, and the culprit tests compile it"
)]
static FILE_CLOSURE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\{closure:((?:/|[A-Za-z]:[\\/])[^{}]*):(\d+)\}").expect("a valid pattern"));

/// The name with the path of each PHP 8.4 file closure relative to `root`, for example
/// `{closure:routes/web.php:13}`. A path outside `root`, or with no `root`, keeps its basename.
fn short_closure_paths(name: &str, root: Option<&str>) -> String {
    if !name.contains(CLOSURE_PREFIX) {
        return name.to_owned();
    }
    FILE_CLOSURE
        .replace_all(name, |captures: &regex::Captures<'_>| {
            let path = &captures[1];
            let short = root
                .and_then(|root| path.strip_prefix(root))
                .filter(|rest| !rest.is_empty())
                .map_or_else(|| basename(path).to_owned(), str::to_owned);
            format!("{CLOSURE_PREFIX}{short}:{}}}", &captures[2])
        })
        .into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Endpoint;
    use crate::model::{ExceptionList, Message, Source, Stacktrace};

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
                    raw_stacktrace: None,
                }],
            }),
            stacktrace: None,
            raw_stacktrace: None,
            breadcrumbs: None,
            user: None,
            request: None,
            contexts: None,
            tags: None,
            extra: None,
            fingerprint: None,
            sdk: None,
            modules: None,
            debug_meta: None,
            source: Source {
                protocol: Protocol::Sentry,
                endpoint: Endpoint::Envelope,
            },
        }
    }

    #[test]
    fn line_numbers_do_not_change_the_fingerprint() {
        let a = group(&event("KeyError", "x", vec![frame("views", "refund", 10, true)]));
        let b = group(&event("KeyError", "y", vec![frame("views", "refund", 99, true)]));
        assert_eq!(a.fingerprint, b.fingerprint);
        assert_eq!(a.fingerprint.len(), 64);
    }

    #[test]
    fn a_different_in_app_function_is_a_different_issue() {
        let a = group(&event("KeyError", "x", vec![frame("views", "refund", 10, true)]));
        let b = group(&event("KeyError", "x", vec![frame("views", "charge", 10, true)]));
        assert_ne!(a.fingerprint, b.fingerprint);
    }

    #[test]
    fn library_frames_do_not_count_but_the_secondary_hash_has_them() {
        let a = group(&event(
            "KeyError",
            "x",
            vec![frame("lib", "one", 1, false), frame("views", "refund", 10, true)],
        ));
        let b = group(&event(
            "KeyError",
            "x",
            vec![frame("lib", "two", 1, false), frame("views", "refund", 10, true)],
        ));
        assert_eq!(a.fingerprint, b.fingerprint);
        assert_ne!(a.secondary_hash, b.secondary_hash);

        // The same frames with other in-app flags: other fingerprint, same
        // secondary hash.
        let c = group(&event(
            "KeyError",
            "x",
            vec![frame("lib", "one", 1, true), frame("views", "refund", 10, true)],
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
            normalize_message("User 42 id 7c9e6679-7425-44de-944b-e07fc1f90ae7 at 0x1f ip 192.168.0.1 hash deadbeef01"),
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
            vec![frame("views", "refund", 1, true), frame("lib", "get", 2, false)],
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

    fn php_frame(abs_path: &str, root: &str, function: &str) -> Frame {
        let mut frame = frame("x", function, 9, true);
        frame.filename = abs_path.strip_prefix(root).map(str::to_owned);
        frame.abs_path = Some(abs_path.into());
        frame
    }

    fn php_event(frames: Vec<Frame>) -> Event {
        let mut event = event("RuntimeException", "boom", frames);
        event.platform = "php".into();
        event
    }

    #[test]
    fn plain_closures_reads_each_php_8_4_closure_name_as_closure() {
        assert_eq!(plain_closures("App\\Svc::call"), "App\\Svc::call");
        assert_eq!(plain_closures("App\\Svc::{closure}"), "App\\Svc::{closure}");
        assert_eq!(
            plain_closures("Illuminate\\Pipeline\\Pipeline::{closure:Illuminate\\Pipeline\\Pipeline::carry():194}"),
            "Illuminate\\Pipeline\\Pipeline::{closure}"
        );
        assert_eq!(
            plain_closures("P::{closure:{closure:P::carry():194}:195}"),
            "P::{closure}"
        );
        assert_eq!(plain_closures("{closure:/srv/app/routes/web.php:13}"), "{closure}");
        assert_eq!(
            plain_closures("{closure:a.php:1} and {closure:b.php:2}"),
            "{closure} and {closure}"
        );
        // A name that the ingest cut has no closing brace.
        assert_eq!(plain_closures("P::{closure:{closure:/very/long/pa"), "P::{closure}");
    }

    #[test]
    fn a_vendor_closure_line_does_not_change_the_fingerprint() {
        let name = |line: u32| {
            format!(
                "Illuminate\\Pipeline\\Pipeline::{{closure:{{closure:Illuminate\\Pipeline\\Pipeline::carry():{line}}}:{}}}",
                line + 1
            )
        };
        let a = group(&php_event(vec![php_frame(
            "/srv/app/app/Auth.php",
            "/srv/app/",
            &name(194),
        )]));
        let b = group(&php_event(vec![php_frame(
            "/srv/app/app/Auth.php",
            "/srv/app/",
            &name(201),
        )]));
        assert_eq!(a.fingerprint, b.fingerprint);
        assert_eq!(a.secondary_hash, b.secondary_hash);
        // v0.3.3 split them.
        let (a_old, b_old) = (a.legacy.expect("legacy"), b.legacy.expect("legacy"));
        assert_ne!(a_old.fingerprint, b_old.fingerprint);
        assert_ne!(a_old.fingerprint, a.fingerprint);
    }

    #[test]
    fn a_deploy_folder_does_not_change_the_fingerprint() {
        let release = |folder: &str| {
            let root = format!("/srv/app/releases/{folder}/");
            php_event(vec![php_frame(
                &format!("{root}app/Svc.php"),
                &root,
                &format!("{{closure:{root}app/Svc.php:9}}"),
            )])
        };
        assert_eq!(
            group(&release("20261201")).fingerprint,
            group(&release("20261215")).fingerprint
        );
    }

    #[test]
    fn php_8_3_and_php_8_4_closure_names_have_one_fingerprint() {
        let php83 = group(&php_event(vec![php_frame(
            "/srv/app/app/Auth.php",
            "/srv/app/",
            "P::{closure}",
        )]));
        let php84 = group(&php_event(vec![php_frame(
            "/srv/app/app/Auth.php",
            "/srv/app/",
            "P::{closure:P::carry():194}",
        )]));
        assert_eq!(php83.fingerprint, php84.fingerprint);
        // The PHP 8.3 name has no legacy hash: v0.3.3 computed the same fingerprint.
        assert!(php83.legacy.is_none());
        assert!(php84.legacy.is_some());
    }

    #[test]
    fn the_names_with_no_php_8_4_closure_keep_their_fingerprint() {
        // The hash of v0.3.3 for this event. A change here splits the issues that exist.
        let grouping = group(&event("KeyError", "x", vec![frame("views", "refund", 10, true)]));
        assert_eq!(
            grouping.fingerprint,
            hashes(
                &event("KeyError", "x", vec![frame("views", "refund", 10, true)]),
                Names::Raw
            )
            .0
        );
        assert!(grouping.legacy.is_none());
    }

    #[test]
    fn a_closure_in_a_vendor_frame_changes_only_the_legacy_secondary_hash() {
        let mut vendor = php_frame(
            "/srv/app/vendor/laravel/Pipeline.php",
            "/srv/app/",
            "Pipeline::{closure:Pipeline::carry():194}",
        );
        vendor.in_app = false;
        let grouping = group(&php_event(vec![
            vendor,
            php_frame("/srv/app/app/Auth.php", "/srv/app/", "Auth::handle"),
        ]));
        // The in-app frames have no closure name, so the fingerprint of v0.3.3 is the same. The
        // hash of all the frames is not, and the worker must update the issue of v0.3.3.
        let legacy = grouping.legacy.expect("legacy");
        assert_eq!(legacy.fingerprint, grouping.fingerprint);
        assert_ne!(legacy.secondary_hash, grouping.secondary_hash);
        assert!(legacy.secondary_hash.is_some());
    }

    #[test]
    fn the_legacy_hashes_expand_default_in_a_custom_fingerprint() {
        let mut event = php_event(vec![php_frame(
            "/srv/app/app/Auth.php",
            "/srv/app/",
            "P::{closure:P::carry():194}",
        )]);
        event.fingerprint = Some(vec!["checkout".into()]);
        assert!(group(&event).legacy.is_none());
        event.fingerprint = Some(vec!["{{ default }}".into(), "checkout".into()]);
        let grouping = group(&event);
        let legacy = grouping.legacy.expect("legacy");
        assert_ne!(legacy.fingerprint, grouping.fingerprint);
        assert!(legacy.secondary_hash.is_none());
    }

    #[test]
    fn the_culprit_of_a_file_closure_is_relative_to_the_project() {
        let culprit = |function: &str| {
            group(&php_event(vec![php_frame(
                "/srv/app/routes/web.php",
                "/srv/app/",
                function,
            )]))
            .culprit
        };
        assert_eq!(
            culprit("Illuminate\\Routing\\RouteFileRegistrar::{closure:{closure:/srv/app/routes/web.php:13}:21}")
                .as_deref(),
            Some("Illuminate\\Routing\\RouteFileRegistrar::{closure:{closure:routes/web.php:13}:21}")
        );
        // A path outside the project keeps its basename.
        assert_eq!(
            culprit("{closure:/usr/share/php/boot.php:4}").as_deref(),
            Some("{closure:boot.php:4}")
        );
        // A method closure has no path, and stays.
        assert_eq!(
            culprit("P::{closure:P::carry():194}").as_deref(),
            Some("P::{closure:P::carry():194}")
        );
        // With no relative filename, there is no project folder: the basename shows.
        let mut frame = php_frame(
            "/srv/app/routes/web.php",
            "/srv/app/",
            "{closure:/srv/app/routes/web.php:13}",
        );
        frame.filename = frame.abs_path.clone();
        assert_eq!(
            group(&php_event(vec![frame])).culprit.as_deref(),
            Some("{closure:web.php:13}")
        );
    }
}
