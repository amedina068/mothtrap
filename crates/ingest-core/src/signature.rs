//! The signature of an event before the normalizer: a cheap key that groups the events of a loop
//! at the door of the ingest.
//!
//! The grouping needs the normalized event, the source maps and the PII rules, so only the worker
//! can compute it. The door must know the events of a loop before they take a token of the rate
//! limit. It reads the same facts from the JSON, with no copy of the other fields.
//!
//! Two events of one project with the same signature always go into the same issue. Two events of
//! one issue can have different signatures, for example two callers of one function. Then each
//! signature counts alone, and the worker applies the limit of the issue.

use std::borrow::Cow;
use std::hash::Hash;

use serde::Deserialize;

use crate::grouping::{DEFAULT_MARKERS, normalize_message};
use crate::limits::{MAX_EXCEPTIONS, MAX_FRAMES};
use crate::normalize::default_in_app_for;

/// An event with more bytes has no signature. The worker can cut such an event before the
/// grouping, and then the signature is not exact.
pub const MAX_SIGNED_BYTES: usize = 256 * 1024;

/// The facts that select the issue of an event and its counters. The worker counts each event of a
/// signature on one issue, one level, one environment and one release.
#[derive(Debug, PartialEq, Eq, Hash, Deserialize)]
pub struct Facts<'a> {
    #[serde(default, borrow)]
    platform: Option<Cow<'a, str>>,
    #[serde(default, borrow)]
    level: Option<Cow<'a, str>>,
    #[serde(default, borrow)]
    release: Option<Cow<'a, str>>,
    #[serde(default, borrow)]
    dist: Option<Cow<'a, str>>,
    #[serde(default, borrow)]
    environment: Option<Cow<'a, str>>,
    #[serde(default, borrow)]
    fingerprint: Option<Vec<Cow<'a, str>>>,
    #[serde(default, borrow)]
    message: Option<Message<'a>>,
    #[serde(default, borrow)]
    exceptions: Option<Vec<Exception<'a>>>,
}

#[derive(Debug, PartialEq, Eq, Hash, Deserialize)]
#[serde(untagged)]
enum Message<'a> {
    Text(#[serde(borrow)] Cow<'a, str>),
    Parts {
        #[serde(default, borrow)]
        template: Option<Cow<'a, str>>,
        #[serde(default, borrow)]
        formatted: Option<Cow<'a, str>>,
    },
}

#[derive(Debug, PartialEq, Eq, Hash, Deserialize)]
struct Exception<'a> {
    #[serde(default, borrow, rename = "type")]
    ty: Option<Cow<'a, str>>,
    #[serde(default, borrow)]
    message: Option<Cow<'a, str>>,
    #[serde(default, borrow)]
    frames: Option<Vec<Frame<'a>>>,
}

#[derive(Debug, PartialEq, Eq, Hash, Deserialize)]
struct Frame<'a> {
    #[serde(default, borrow)]
    file: Option<Cow<'a, str>>,
    #[serde(default, borrow)]
    abs_path: Option<Cow<'a, str>>,
    #[serde(default, borrow)]
    module: Option<Cow<'a, str>>,
    #[serde(default, borrow)]
    function: Option<Cow<'a, str>>,
    #[serde(default)]
    line: Option<u64>,
    #[serde(default)]
    column: Option<u64>,
    #[serde(default)]
    in_app: Option<bool>,
}

/// Reads the facts of the `data` object of an event item. `None` when a field has a type that the
/// protocol does not define, or when the event is large. The normalizer can still read such an
/// event.
#[must_use]
pub fn facts(data: &str) -> Option<Facts<'_>> {
    if data.len() > MAX_SIGNED_BYTES {
        return None;
    }
    let mut facts: Facts<'_> = serde_json::from_str(data).ok()?;
    let custom = facts
        .fingerprint
        .as_ref()
        .is_some_and(|parts| !parts.is_empty() && !parts.iter().any(|part| DEFAULT_MARKERS.contains(&part.trim())));
    if custom {
        // The grouping reads only the fingerprint.
        facts.message = None;
        facts.exceptions = None;
        return Some(facts);
    }
    let by_frames = facts.groups_by_frames();
    let plain = |text: &mut Option<Cow<'_, str>>| {
        if by_frames {
            *text = None;
        } else if let Some(text) = text {
            *text = Cow::Owned(normalize_message(text));
        }
    };
    for exception in facts.exceptions.iter_mut().flatten() {
        plain(&mut exception.message);
    }
    match &mut facts.message {
        Some(Message::Text(text)) => *text = Cow::Owned(normalize_message(text)),
        Some(Message::Parts { template, formatted }) => {
            for text in [template, formatted].into_iter().flatten() {
                *text = Cow::Owned(normalize_message(text));
            }
        }
        None => {}
    }
    Some(facts)
}

impl Facts<'_> {
    /// True when the grouping reads the frames and not the message of the exception: a frame is an
    /// app frame. A source map can change the app frames of a script, and the normalizer can cut a
    /// long list. In these cases the message stays in the signature.
    fn groups_by_frames(&self) -> bool {
        let platform = self.platform.as_deref().unwrap_or_default().to_ascii_lowercase();
        let exceptions = self.exceptions.as_deref().unwrap_or_default();
        platform != "javascript"
            && exceptions.len() <= MAX_EXCEPTIONS
            && exceptions.iter().all(|exception| {
                exception
                    .frames
                    .as_ref()
                    .is_none_or(|frames| frames.len() <= MAX_FRAMES)
            })
            && exceptions
                .iter()
                .filter(|exception| exception.ty.as_deref().is_some_and(|ty| !ty.is_empty()))
                .flat_map(|exception| exception.frames.iter().flatten())
                .any(|frame| {
                    frame.in_app.unwrap_or_else(|| {
                        default_in_app_for(&platform, frame.abs_path.as_deref(), frame.file.as_deref())
                    })
                })
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::facts;
    use crate::grouping::group;
    use crate::model::Endpoint;
    use crate::normalize::{Received, mothtrap};

    fn issue(data: &Value) -> String {
        let received = Received {
            event_id: "0198c6b2-3f7a-7e2b-9b57-0c8e4a1d2f35".into(),
            received_at: crate::time::parse_text("2026-12-23T10:00:00Z").unwrap(),
            client_ip: None,
            endpoint: Endpoint::Batch,
        };
        group(&mothtrap::normalize(data, &mothtrap::Batch::default(), &received).unwrap()).fingerprint
    }

    fn event(ty: &str, message: &str, function: &str) -> Value {
        json!({
            "platform": "php",
            "level": "error",
            "release": "1.0",
            "environment": "production",
            "exceptions": [{
                "type": ty,
                "message": message,
                "frames": [{ "file": "app/Svc.php", "function": function, "line": 9, "in_app": true }],
            }],
        })
    }

    fn same(a: &Value, b: &Value) -> bool {
        let (a_text, b_text) = (a.to_string(), b.to_string());
        let same = facts(&a_text).unwrap() == facts(&b_text).unwrap();
        // The rule of the module: one signature is one issue.
        assert!(
            !same || issue(a) == issue(b),
            "{a} and {b} have one signature and two issues"
        );
        same
    }

    #[test]
    fn the_events_of_a_loop_have_one_signature() {
        let first = event("RuntimeException", "Order 17 of ana failed", "pay");
        let mut second = event("RuntimeException", "Order 18 of luis failed", "pay");
        second["timestamp"] = json!("2026-12-23T10:00:01Z");
        second["user"] = json!({ "id": 8 });
        second["extra"] = json!({ "nested": [1, 2, 3] });

        assert!(same(&first, &second));
    }

    #[test]
    fn each_fact_of_the_grouping_and_of_the_counters_makes_another_signature() {
        let base = event("RuntimeException", "Boom", "pay");

        assert!(!same(&base, &event("LogicException", "Boom", "pay")));
        assert!(!same(&base, &event("RuntimeException", "Boom", "refund")));
        for (key, value) in [
            ("level", json!("fatal")),
            ("release", json!("1.1")),
            ("environment", json!("staging")),
            ("platform", json!("python")),
            ("fingerprint", json!(["mine"])),
        ] {
            let mut other = base.clone();
            other[key] = value;
            assert!(!same(&base, &other), "{key}");
        }
    }

    #[test]
    fn the_message_counts_when_no_frame_is_an_app_frame() {
        let library = |message: &str| {
            let mut event = event("RuntimeException", message, "pay");
            event["exceptions"][0]["frames"][0]["in_app"] = json!(false);
            event
        };
        assert!(same(&library("Order 17 failed"), &library("Order 18 failed")));
        assert!(!same(&library("The disk is full"), &library("The host is gone")));

        // A source map can turn each app frame of a script into a library frame.
        let script = |message: &str| {
            let mut event = event("TypeError", message, "pay");
            event["platform"] = json!("javascript");
            event
        };
        assert!(!same(&script("a is null"), &script("b is null")));

        // The normalizer drops an exception with no type and no message, with its frames.
        let mut one = event("RuntimeException", "The disk is full", "pay");
        one["exceptions"][0]["frames"] = json!([]);
        one["exceptions"]
            .as_array_mut()
            .unwrap()
            .push(json!({ "frames": [{ "file": "app/Svc.php", "in_app": true }] }));
        let mut two = one.clone();
        two["exceptions"][0]["message"] = json!("The host is gone");
        assert!(!same(&one, &two));
    }

    #[test]
    fn a_message_event_groups_by_its_template() {
        let message =
            |template: &str, formatted: &str| json!({ "message": { "template": template, "formatted": formatted } });

        assert!(same(
            &json!({ "message": "Slow query 12 ms" }),
            &json!({ "message": "Slow query 90 ms" })
        ));
        assert!(!same(
            &json!({ "message": "Slow query" }),
            &json!({ "message": "No disk" })
        ));
        assert!(!same(
            &message("User {} left", "User ana left"),
            &message("User {} came", "User ana came")
        ));
    }

    #[test]
    fn a_fingerprint_of_the_sdk_replaces_the_default_facts() {
        let with = |fingerprint: Value, function: &str| {
            let mut event = event("RuntimeException", "Boom", function);
            event["fingerprint"] = fingerprint;
            event
        };
        assert!(same(&with(json!(["pay"]), "a"), &with(json!(["pay"]), "b")));
        assert!(!same(
            &with(json!(["{{ default }}", "pay"]), "a"),
            &with(json!(["{{ default }}", "pay"]), "b")
        ));
        assert!(!same(&with(json!([]), "a"), &with(json!([]), "b")));
    }

    #[test]
    fn an_event_with_an_unusual_type_or_a_large_event_has_no_signature() {
        assert!(facts(r#"{"exceptions": [{"type": 7}]}"#).is_none());
        assert!(facts(r#"{"exceptions": {"type": "E"}}"#).is_none());
        assert!(facts(&json!({ "extra": { "a": "x".repeat(super::MAX_SIGNED_BYTES) } }).to_string()).is_none());
        assert!(facts("{}").is_some());
    }
}
