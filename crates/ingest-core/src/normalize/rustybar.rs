//! The input of the protocol v1: the `data` object of an `event` item of a
//! batch (`POST /api/ingest/v1/batch`). `docs/ingest-v1.md`, section 13,
//! gives the map to the model.
//!
//! This first normalizer maps the fields that the dashboard needs to show an
//! event: the id, the times, the level, the platform, the message, the
//! exceptions with their frames, the stack trace, the release fields, the
//! tags, `extra`, `fingerprint`, `modules` and the SDK of the batch. The
//! next step (slice S4) maps `user`, `request`, `breadcrumbs`, `contexts`
//! and `trace`, the clock correction and the module rule of JavaScript
//! frames. Until then, the normalizer drops these fields.
//!
//! The SDK sends `exceptions` and `frames` newest first. The model keeps
//! them oldest first, so the normalizer reverses each list.

use serde_json::{Map, Value};

use super::sentry::{fingerprint, sdk, tags};
use super::{
    NormalizeError, Received, boolean, context_line, cut, finish, free_object, free_value, level, platform,
    post_context, pre_context, string_map, text, unsigned,
};
use crate::limits::{
    KEEP_OLDEST_FRAMES, MAX_DIST_CHARS, MAX_ENVIRONMENT_CHARS, MAX_EXCEPTION_TYPE_CHARS, MAX_EXCEPTIONS, MAX_FRAMES,
    MAX_LOGGER_CHARS, MAX_MECHANISM_TYPE_CHARS, MAX_MESSAGE_CHARS, MAX_PATH_CHARS, MAX_RELEASE_CHARS,
    MAX_SERVER_NAME_CHARS, MAX_SYMBOL_CHARS, MAX_TRANSACTION_CHARS,
};
use crate::model::{
    Event, Exception, ExceptionList, Frame, Level, Mechanism, Message, Protocol, Sdk, Source, Stacktrace,
};
use crate::time::{parse_value, to_model};

/// The SDK name of a batch with no `sdk` object.
pub const UNKNOWN_SDK: &str = "unknown";

/// The fields of the batch that each event of the batch gets. The HTTP
/// handler writes them into the spool record of each event item.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Batch {
    /// The `sdk` object of the batch.
    pub sdk: Option<Value>,
    /// The `sent_at` time of the batch, as the SDK sent it. The clock
    /// correction of slice S4 reads it.
    pub sent_at: Option<String>,
}

/// Normalizes the `data` object of one event item into the model. A
/// missing or bad field gets its default, so the result is always a valid
/// event.
///
/// # Errors
///
/// Returns `NormalizeError::NotAnObject` when `data` is not a JSON object.
pub fn normalize(data: &Value, batch: &Batch, received: &Received) -> Result<Event, NormalizeError> {
    let clean = super::without_nul(data);
    let Value::Object(input) = &*clean else {
        return Err(NormalizeError::NotAnObject);
    };
    let get = |key: &str| input.get(key).filter(|value| !value.is_null());
    let timestamp = get("timestamp").and_then(parse_value).unwrap_or(received.received_at);

    let mut event = Event {
        event_id: received.event_id.clone(),
        timestamp: to_model(&timestamp),
        received_at: to_model(&received.received_at),
        platform: platform(get("platform")),
        level: level(get("level")).unwrap_or(Level::Error),
        logger: text(get("logger"), MAX_LOGGER_CHARS),
        transaction: text(get("transaction"), MAX_TRANSACTION_CHARS),
        server_name: text(get("server_name"), MAX_SERVER_NAME_CHARS),
        release: text(get("release"), MAX_RELEASE_CHARS),
        dist: text(get("dist"), MAX_DIST_CHARS),
        environment: text(get("environment"), MAX_ENVIRONMENT_CHARS),
        message: get("message").and_then(message),
        exception: get("exceptions").and_then(exceptions),
        stacktrace: get("stacktrace").and_then(stacktrace),
        breadcrumbs: None,
        user: None,
        request: None,
        contexts: None,
        tags: get("tags").and_then(tags),
        extra: free_object(get("extra")),
        fingerprint: get("fingerprint").and_then(fingerprint),
        sdk: Some(batch_sdk(batch.sdk.as_ref())),
        modules: string_map(get("modules")),
        source: Source {
            protocol: Protocol::Rustybar,
            endpoint: received.endpoint,
        },
    };
    finish(&mut event);

    Ok(event)
}

/// The SDK of the batch. A batch with no `sdk` object, or with no
/// `sdk.name`, gets `{"name": "unknown"}`.
fn batch_sdk(value: Option<&Value>) -> Sdk {
    let clean = value.map(super::without_nul);
    clean.as_deref().and_then(sdk).unwrap_or_else(|| Sdk {
        name: UNKNOWN_SDK.into(),
        version: None,
        integrations: None,
        packages: None,
    })
}

/// `message`: `formatted` is the text, `template` and `params` are
/// optional. A message with no `formatted` uses its `template`. A string
/// is the formatted text.
fn message(value: &Value) -> Option<Message> {
    match value {
        Value::String(text) if !text.is_empty() => Some(Message {
            formatted: cut(text, MAX_MESSAGE_CHARS),
            message: None,
            params: None,
        }),
        Value::Object(map) => {
            let template = text(map.get("template"), MAX_MESSAGE_CHARS);
            let formatted = text(map.get("formatted"), MAX_MESSAGE_CHARS).or_else(|| template.clone())?;
            let params = match map.get("params") {
                Some(Value::Array(items)) if !items.is_empty() => {
                    Some(items.iter().map(|item| free_value(item, 1)).collect())
                }
                _ => None,
            };
            Some(Message {
                formatted,
                message: template,
                params,
            })
        }
        _ => None,
    }
}

/// `exceptions`, newest first. The model keeps the newest 10, oldest first.
fn exceptions(value: &Value) -> Option<ExceptionList> {
    let mut values: Vec<Exception> = value
        .as_array()?
        .iter()
        .filter_map(exception)
        .take(MAX_EXCEPTIONS)
        .collect();
    values.reverse();
    (!values.is_empty()).then_some(ExceptionList { values })
}

fn exception(value: &Value) -> Option<Exception> {
    let map = value.as_object()?;
    let ty = text(map.get("type"), MAX_EXCEPTION_TYPE_CHARS);
    let value = text(map.get("message"), MAX_MESSAGE_CHARS);
    if ty.is_none() && value.is_none() {
        return None;
    }
    Some(Exception {
        ty,
        value,
        module: text(map.get("module"), MAX_EXCEPTION_TYPE_CHARS),
        mechanism: map.get("mechanism").and_then(mechanism),
        stacktrace: map.get("frames").and_then(frames),
    })
}

/// `mechanism`: `type` is required. The model keeps `handled`,
/// `synthetic` and `data`.
fn mechanism(value: &Value) -> Option<Mechanism> {
    let map = value.as_object()?;
    Some(Mechanism {
        ty: text(map.get("type"), MAX_MECHANISM_TYPE_CHARS)?,
        handled: boolean(map.get("handled")),
        synthetic: boolean(map.get("synthetic")),
        description: None,
        source: None,
        exception_id: None,
        parent_id: None,
        data: free_object(map.get("data")),
    })
}

fn stacktrace(value: &Value) -> Option<Stacktrace> {
    frames(value.get("frames")?)
}

/// A list of frames, newest first. The model keeps them oldest first, and
/// at most `MAX_FRAMES`: the oldest 50 and the newest 200. The normalizer
/// maps only the frames that it keeps.
fn frames(value: &Value) -> Option<Stacktrace> {
    let objects: Vec<&Map<String, Value>> = value.as_array()?.iter().rev().filter_map(Value::as_object).collect();
    let count = objects.len();
    let kept: Vec<Frame> = if count <= MAX_FRAMES {
        objects.into_iter().map(frame).collect()
    } else {
        let newest = MAX_FRAMES - KEEP_OLDEST_FRAMES;
        let oldest = objects.iter().take(KEEP_OLDEST_FRAMES);
        oldest
            .chain(objects.iter().skip(count - newest))
            .copied()
            .map(frame)
            .collect()
    };
    (!kept.is_empty()).then_some(Stacktrace { frames: kept })
}

fn frame(map: &Map<String, Value>) -> Frame {
    let filename = text(map.get("file"), MAX_PATH_CHARS);
    let abs_path = text(map.get("abs_path"), MAX_PATH_CHARS);
    let in_app =
        boolean(map.get("in_app")).unwrap_or_else(|| super::default_in_app(abs_path.as_deref(), filename.as_deref()));
    let context = map.get("context").and_then(Value::as_object);
    Frame {
        module: text(map.get("module"), MAX_SYMBOL_CHARS),
        function: text(map.get("function"), MAX_SYMBOL_CHARS),
        lineno: unsigned(map.get("line")),
        colno: unsigned(map.get("column")),
        in_app,
        pre_context: context.and_then(|context| pre_context(context.get("pre"))),
        context_line: context.and_then(|context| context_line(context.get("line"))),
        post_context: context.and_then(|context| post_context(context.get("post"))),
        vars: free_object(map.get("vars")),
        filename,
        abs_path,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Endpoint;
    use serde_json::json;

    fn received() -> Received {
        Received {
            event_id: "0f8a3c1e-6b2d-4f7a-9c1e-2d3b4a5c6d7e".into(),
            received_at: crate::time::parse_text("2026-12-16T10:00:01Z").unwrap(),
            client_ip: Some("203.0.113.9".into()),
            endpoint: Endpoint::Batch,
        }
    }

    fn batch() -> Batch {
        Batch {
            sdk: Some(json!({"name": "rustybar.php", "version": "1.0.0"})),
            sent_at: Some("2026-12-16T10:00:00.250Z".into()),
        }
    }

    #[test]
    fn the_smallest_batch_gets_the_defaults() {
        let data = json!({"level": "error", "message": {"formatted": "Hello from curl"}});
        let event = normalize(&data, &Batch::default(), &received()).unwrap();

        assert_eq!(event.event_id, "0f8a3c1e-6b2d-4f7a-9c1e-2d3b4a5c6d7e");
        assert_eq!(event.timestamp, "2026-12-16T10:00:01.000000Z");
        assert_eq!(event.platform, "other");
        assert_eq!(event.level, Level::Error);
        assert_eq!(event.message.unwrap().formatted, "Hello from curl");
        assert_eq!(event.sdk.unwrap().name, UNKNOWN_SDK);
        assert_eq!(event.source.protocol, Protocol::Rustybar);
        assert_eq!(event.source.endpoint, Endpoint::Batch);
    }

    #[test]
    fn the_first_fields_map_to_the_model() {
        let data = json!({
            "timestamp": "2026-12-16T11:00:00+01:00",
            "level": "LOUD",
            "platform": "PHP",
            "release": "shop@2.4.0",
            "environment": "production",
            "message": {"formatted": "Order 7 failed", "template": "Order {order} failed", "params": [7]},
        });
        let event = normalize(&data, &batch(), &received()).unwrap();

        assert_eq!(event.timestamp, "2026-12-16T10:00:00.000000Z");
        assert_eq!(event.level, Level::Error);
        assert_eq!(event.platform, "php");
        assert_eq!(event.release.as_deref(), Some("shop@2.4.0"));
        assert_eq!(event.environment.as_deref(), Some("production"));
        let message = event.message.unwrap();
        assert_eq!(message.formatted, "Order 7 failed");
        assert_eq!(message.message.as_deref(), Some("Order {order} failed"));
        assert_eq!(message.params, Some(vec![json!(7)]));
        let sdk = event.sdk.unwrap();
        assert_eq!(
            (sdk.name.as_str(), sdk.version.as_deref()),
            ("rustybar.php", Some("1.0.0"))
        );
    }

    #[test]
    fn exceptions_and_frames_are_reversed() {
        let data = json!({
            "exceptions": [
                {
                    "type": "RuntimeException",
                    "message": "Card declined",
                    "mechanism": {"type": "laravel.exception_handler", "handled": false, "description": "dropped"},
                    "frames": [
                        {"function": "charge", "file": "app/Payments.php", "line": 44, "column": 9,
                         "context": {"pre": ["a"], "line": "throw", "post": ["b"]}},
                        {"function": "dispatch", "abs_path": "/srv/shop/vendor/laravel/Router.php", "line": 46}
                    ]
                },
                {"type": "GuzzleException", "message": "402"}
            ]
        });
        let event = normalize(&data, &batch(), &received()).unwrap();
        let values = event.exception.unwrap().values;

        assert_eq!(values[0].ty.as_deref(), Some("GuzzleException"));
        assert_eq!(values[1].ty.as_deref(), Some("RuntimeException"));
        assert_eq!(values[1].value.as_deref(), Some("Card declined"));
        let mechanism = values[1].mechanism.as_ref().unwrap();
        assert_eq!(mechanism.ty, "laravel.exception_handler");
        assert_eq!(mechanism.handled, Some(false));
        assert_eq!(mechanism.description, None);
        let frames = &values[1].stacktrace.as_ref().unwrap().frames;
        assert_eq!(frames[0].function.as_deref(), Some("dispatch"));
        assert!(!frames[0].in_app);
        assert_eq!(frames[1].function.as_deref(), Some("charge"));
        assert_eq!(frames[1].filename.as_deref(), Some("app/Payments.php"));
        assert_eq!((frames[1].lineno, frames[1].colno), (Some(44), Some(9)));
        assert!(frames[1].in_app);
        assert_eq!(frames[1].context_line.as_deref(), Some("throw"));
        assert_eq!(frames[1].pre_context, Some(vec!["a".to_owned()]));
        assert_eq!(frames[1].post_context, Some(vec!["b".to_owned()]));
    }

    #[test]
    fn the_newest_10_exceptions_and_the_kept_frames() {
        let exceptions: Vec<Value> = (0..12).map(|n| json!({"type": format!("E{n}")})).collect();
        let frames: Vec<Value> = (0..300).map(|n| json!({"line": n + 1})).collect();
        let data = json!({"exceptions": exceptions, "stacktrace": {"frames": frames}});
        let event = normalize(&data, &batch(), &received()).unwrap();

        let values = event.exception.unwrap().values;
        assert_eq!(values.len(), 10);
        assert_eq!(values[0].ty.as_deref(), Some("E9"));
        assert_eq!(values[9].ty.as_deref(), Some("E0"));
        let frames = event.stacktrace.unwrap().frames;
        assert_eq!(frames.len(), MAX_FRAMES);
        // The wire order is newest first: line 300 is the oldest frame.
        assert_eq!(frames[0].lineno, Some(300));
        assert_eq!(frames[49].lineno, Some(251));
        assert_eq!(frames[50].lineno, Some(200));
        assert_eq!(frames[249].lineno, Some(1));
    }

    #[test]
    fn a_long_function_name_is_cut_to_the_model_limit() {
        let name = "f".repeat(1024);
        let data = json!({"stacktrace": {"frames": [{"function": name}]}});
        let event = normalize(&data, &batch(), &received()).unwrap();
        let function = event.stacktrace.unwrap().frames[0].function.clone().unwrap();

        assert_eq!(function.chars().count(), MAX_SYMBOL_CHARS);
        assert!(function.ends_with("..."));
    }

    #[test]
    fn an_event_with_no_message_and_no_exception_is_unlabeled() {
        let event = normalize(&json!({}), &batch(), &received()).unwrap();
        assert_eq!(event.message.unwrap().formatted, super::super::UNLABELED);
    }

    #[test]
    fn data_that_is_not_an_object_is_refused() {
        assert_eq!(
            normalize(&json!([1]), &batch(), &received()),
            Err(NormalizeError::NotAnObject)
        );
    }

    #[test]
    fn nul_is_removed() {
        let data: Value =
            serde_json::from_str(r#"{"message": {"formatted": "a\u0000b"}, "tags": {"k\u0000": "v\u0000"}}"#).unwrap();
        let batch = Batch {
            sdk: Some(serde_json::from_str(r#"{"name": "rustybar\u0000.php"}"#).unwrap()),
            sent_at: None,
        };
        let event = normalize(&data, &batch, &received()).unwrap();
        let text = serde_json::to_string(&event).unwrap();

        assert!(!text.contains("\\u0000"), "{text}");
        assert_eq!(event.sdk.unwrap().name, "rustybar.php");
    }
}
