//! The grouping of events into issues. `version_2` has the rules. The `fingerprint` of the SDK wins,
//! and `{{ default }}` in it expands to the default hash.
//!
//! The issues of the projects have the hashes, so a change of a hash needs a new version. This file
//! also has version 1, the rules of the issues from before version 2. The ingest runs it only to find
//! such an issue (`Old`). The issue then takes the new hash, so the owner sees one list of issues with
//! no choice and no step. Version 1 never changes. It has this order:
//!
//! 1. The SDK `fingerprint`.
//! 2. The exception type plus the in-app frames. Each frame gives its module
//!    or file basename and its function. Line numbers do not count. A second
//!    hash of all the frames lets an event join an issue when only the
//!    in-app flags changed.
//! 3. The exception type plus the normalized message.
//!
//! Version 3 is version 2 for an inline script: its page does not count, and its column does. Only an event
//! whose default hash of version 2 reads such a frame has it. Each other event stays in version 2, so it
//! keeps its hash and never looks for an issue of version 2 with another hash. An event of version 3 also
//! has its hashes of version 2 (`Grouping::version_2`), which find the issue from before.
//!
//! The hashes are SHA-256 as 64 lowercase hex characters. The input of each default hash starts with
//! the version, so a hash of version 2 is never a hash of version 1.
//!
//! PHP 8.4 and later put the place of a closure into its name, for example
//! `{closure:App\Svc::call():9}` or `{closure:/srv/app/routes/web.php:13}`.
//! The hashes read each `{closure:…}` as `{closure}`, the name of PHP 8.3, so
//! a line, a folder or a PHP upgrade does not make a new issue.

mod message;
mod version_2;

use std::borrow::Cow;
use std::sync::LazyLock;

use regex::Regex;
use sha2::{Digest, Sha256};

use crate::model::{Event, Exception, Frame, Level};
use crate::normalize::cut_owned;
use crate::scope::Scope;

pub(crate) use version_2::has_no_name;

/// The rules that make the hashes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Version {
    /// The rules of the issues from before version 2.
    One,
    /// One cause is one issue.
    Two,
    /// Version 2 for an event of an inline script: the page does not count, and the column does.
    Three,
}

impl Version {
    /// The version of each new event with no frame of an inline script.
    pub const CURRENT: Self = Self::Two;

    /// The version of an event, from its hashes of version 2 (`Grouping::version_2`).
    pub const fn of(version_2: Option<&Hashes>) -> Self {
        match version_2 {
            Some(_) => Self::Three,
            None => Self::CURRENT,
        }
    }

    /// The value of `issues.grouping_version`.
    pub const fn number(self) -> i16 {
        match self {
            Self::One => 1,
            Self::Two => 2,
            Self::Three => 3,
        }
    }
}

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
    /// The two hashes of version 2, when the event has other hashes in version 3.
    pub version_2: Option<Hashes>,
    /// `issues.title`: `Type: value` of the last exception, or the message.
    pub title: String,
    /// `issues.culprit`: the newest in-app frame, or the transaction.
    pub culprit: Option<String>,
    /// The level of the event.
    pub level: Level,
}

impl Grouping {
    /// The version of the hashes.
    pub const fn version(&self) -> Version {
        Version::of(self.version_2.as_ref())
    }
}

/// The fingerprint and the secondary hash.
pub type Hashes = (String, Option<String>);

/// The culprit of an inline script with no name of a function. Its module is the path of one page.
pub const INLINE_SCRIPT: &str = "Inline script";

/// The start of a PHP 8.4 closure name.
const CLOSURE_PREFIX: &str = "{closure:";

/// The name of a PHP closure before PHP 8.4.
const CLOSURE: &str = "{closure}";

/// Computes the hashes, the title and the culprit of an event.
pub fn group(event: &Event) -> Grouping {
    let version_2 = hashes(event, Version::Two);
    let version_3 = version_2::reads_a_page(event)
        .then(|| hashes(event, Version::Three))
        // A fingerprint of the app has the same hash in each version.
        .filter(|version_3| *version_3 != version_2);
    let ((fingerprint, secondary_hash), version_2) = match version_3 {
        Some(version_3) => (version_3, Some(version_2)),
        None => (version_2, None),
    };
    Grouping {
        fingerprint,
        secondary_hash,
        version_2,
        title: title(event),
        culprit: culprit(event),
        level: event.level,
    }
}

/// The parts of an event that version 1 reads. The worker keeps them until it knows if the event has
/// an issue, so an event of a known issue does not pay for the old hashes.
#[derive(Debug, Clone, PartialEq)]
pub struct Old(Box<Event>);

impl Old {
    /// Keeps the exceptions, the message and the fingerprint, and frees the large fields.
    pub fn new(mut event: Event) -> Self {
        for frame in event.frames_mut() {
            frame.vars = None;
            frame.pre_context = None;
            frame.context_line = None;
            frame.post_context = None;
        }
        event.breadcrumbs = None;
        event.request = None;
        event.contexts = None;
        event.extra = None;
        event.modules = None;
        event.user = None;
        event.tags = None;
        event.sdk = None;
        event.debug_meta = None;
        event.stacktrace = None;
        event.raw_stacktrace = None;
        if let Some(message) = &mut event.message {
            message.params = None;
        }
        for exception in event.exception.iter_mut().flat_map(|list| &mut list.values) {
            exception.mechanism = None;
            exception.raw_stacktrace = None;
        }
        Self(Box::new(event))
    }

    /// The fingerprint and the secondary hash of version 1.
    pub fn hashes(&self) -> Hashes {
        hashes(&self.0, Version::One)
    }
}

/// The fingerprint and the secondary hash. A fingerprint of the app has the same hash in each
/// version, because the version changes only the default hash.
pub fn hashes(event: &Event, version: Version) -> Hashes {
    let (default_hash, frames_hash) = match version {
        Version::One => default_hashes(event),
        Version::Two | Version::Three => version_2::hashes(event, version),
    };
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

/// The default hash and the hash of all the frames of version 1.
fn default_hashes(event: &Event) -> (String, Option<String>) {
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
            parts.push((format!("type:{}", exception_type(value)), true));
            let frames = frames_of(value);
            for frame in frames {
                has_frames = true;
                // Version 1 is older than the rule of `outside_app`, so its hashes ignore the rule.
                let in_app = frame.in_app || frame.notes.outside_app;
                has_in_app |= in_app;
                parts.push((frame_part(frame), in_app));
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
            let message = exception_message(last);
            hash("message", [exception_type(last), normalize_message(message).as_str()])
        };
        let secondary = has_frames.then(|| hash("frames", all));
        return (primary, secondary);
    }

    (
        hash("message", ["", normalize_message(message_text(event)).as_str()]),
        None,
    )
}

/// The message of an event with no exception: the template, else the text.
fn message_text(event: &Event) -> &str {
    let message = event.message.as_ref();
    message.map_or("", |message| {
        let text = message.for_hash.as_deref().or(message.message.as_deref());
        text.unwrap_or(&message.formatted)
    })
}

/// The message of an exception, with the PII rules for the hash.
fn exception_message(value: &Exception) -> &str {
    value.for_hash.as_deref().or(value.value.as_deref()).unwrap_or("")
}

/// The type of an exception, with the email addresses that the event does not show.
fn exception_type(value: &Exception) -> &str {
    value.type_for_hash.as_deref().or(value.ty.as_deref()).unwrap_or("")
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
    let place = frame.module.as_deref().unwrap_or_else(|| {
        frame
            .filename
            .as_deref()
            .or(frame.abs_path.as_deref())
            .map(basename)
            .unwrap_or_default()
    });
    let function = plain_closures(frame.function.as_deref().unwrap_or("?"));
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

/// The SHA-256 of version 1, the kind and each part, each one followed by a
/// newline, as 64 lowercase hex characters.
fn hash<'a>(kind: &str, parts: impl IntoIterator<Item = &'a str>) -> String {
    let mut hasher = Sha256::new();
    hasher.update(b"v1\n");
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
/// ids and numbers. Version 1 uses this function and its patterns, so they must
/// not change. Version 2 has its own rules in `message/`.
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
    let title = match version_2::main_exception(event) {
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
/// An inline script with no name of a function gives `INLINE_SCRIPT`.
/// A function name of a build, for example `d5`, does not show. The name from the original source
/// does, for example `CartStore.load`.
pub fn culprit(event: &Event) -> Option<String> {
    let frames: &[Frame] = match version_2::main_exception(event) {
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
            if let Some(name) = frame.notes.scope.as_ref().and_then(Scope::name) {
                return Some(name);
            }
            let function = frame.function.as_deref().unwrap_or_default();
            // `openCart/<` of Firefox has no name of its own, but it tells the function around it.
            if frame.notes.inline_script && has_no_name(function) && !function.ends_with("/<") {
                return Some(INLINE_SCRIPT.to_owned());
            }
            frame
                .function
                .as_deref()
                .filter(|_| !frame.notes.build_name)
                .map(|function| short_closure_paths(function, project_root(frames)))
                .or_else(|| frame.module.clone())
                .or_else(|| frame.filename.clone())
        })
        .or_else(|| event.transaction.clone())
        .map(|culprit| cut_owned(culprit, MAX_TITLE_CHARS))
}

/// The project folder, with its last slash: the part of `abs_path` before the relative
/// `filename`. The SDKs send `filename` relative to the project.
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
    use crate::model::{
        Endpoint, ExceptionList, FrameNotes, Mechanism, Message, Object, Protocol, Source, Stacktrace, StringMap, User,
    };

    /// The hashes of version 1, and the title and the culprit.
    fn group(event: &Event) -> Grouping {
        let (fingerprint, secondary_hash) = hashes(event, Version::One);
        Grouping {
            fingerprint,
            secondary_hash,
            ..super::group(event)
        }
    }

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
            source_map_skipped: false,
            notes: FrameNotes::default(),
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
                    type_for_hash: None,
                    for_hash: None,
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
                protocol: Protocol::Rustybar,
                endpoint: Endpoint::Batch,
            },
        }
    }

    /// The worker keeps the old facts of each event of a batch, so they hold no large free data.
    #[test]
    fn the_old_facts_keep_the_hashes_and_drop_the_free_data() {
        let mut full = event("KeyError", "x", vec![frame("views", "refund", 10, true)]);
        let free = Object::from_iter([("list".to_owned(), serde_json::json!([1, 2, 3]))]);
        full.user = Some(User {
            id: None,
            email: None,
            username: None,
            name: None,
            ip_address: None,
            data: Some(free.clone()),
        });
        full.tags = Some(StringMap::from_iter([("tenant".to_owned(), "acme".to_owned())]));
        full.extra = Some(free.clone());
        full.message = Some(Message {
            formatted: "order 7 failed".into(),
            message: None,
            params: Some(vec![serde_json::json!([1, 2, 3])]),
            for_hash: None,
        });
        if let Some(list) = &mut full.exception {
            list.values[0].mechanism = Some(Mechanism {
                ty: "generic".into(),
                handled: None,
                synthetic: None,
                description: None,
                source: None,
                exception_id: None,
                parent_id: None,
                is_exception_group: None,
                data: Some(free),
            });
        }
        let hashes_before = hashes(&full, Version::One);

        let old = Old::new(full);

        assert_eq!(old.hashes(), hashes_before);
        assert!(old.0.user.is_none() && old.0.tags.is_none() && old.0.extra.is_none());
        assert!(old.0.message.as_ref().is_some_and(|message| message.params.is_none()));
        assert!(
            old.0
                .exception
                .iter()
                .flat_map(|list| &list.values)
                .all(|value| value.mechanism.is_none())
        );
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
            for_hash: None,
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
        assert_eq!(php83.secondary_hash, php84.secondary_hash);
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
