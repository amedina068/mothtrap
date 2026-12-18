//! The Sentry input: the `event` item of an envelope, and the body of
//! `/store/`. `docs/event-model.md`, "The Sentry input", gives the rules.

use std::collections::BTreeMap;

use serde_json::{Map, Value};

use super::{
    NormalizeError, Received, boolean, context_line, cut, cut_owned, default_in_app, finish, free_object, free_value,
    level, map_frames, map_newest, platform, post_context, pre_context, query_string, request_body, scalar_string,
    split_url, string_map, text, unsigned,
};
use crate::limits::{
    MAX_BREADCRUMB_CATEGORY_CHARS, MAX_BREADCRUMB_MESSAGE_CHARS, MAX_BREADCRUMB_TYPE_CHARS, MAX_BREADCRUMBS,
    MAX_CONTEXT_VALUE_CHARS, MAX_DIST_CHARS, MAX_ENVIRONMENT_CHARS, MAX_EXCEPTION_TYPE_CHARS, MAX_EXCEPTIONS,
    MAX_FINGERPRINT_PART_CHARS, MAX_IP_ADDRESS_CHARS, MAX_LOGGER_CHARS, MAX_MECHANISM_TYPE_CHARS, MAX_MESSAGE_CHARS,
    MAX_PATH_CHARS, MAX_RELEASE_CHARS, MAX_SDK_NAME_CHARS, MAX_SDK_PACKAGE_NAME_CHARS, MAX_SDK_VERSION_CHARS,
    MAX_SERVER_NAME_CHARS, MAX_SYMBOL_CHARS, MAX_TAG_KEY_CHARS, MAX_TAG_VALUE_CHARS, MAX_TRANSACTION_CHARS,
    MAX_URL_CHARS, MAX_USER_EMAIL_CHARS, MAX_USER_ID_CHARS,
};
use crate::model::{
    Breadcrumb, Contexts, DebugImage, DebugMeta, DeviceContext, Event, Exception, ExceptionList, Frame, Level,
    Mechanism, Message, NamedContext, Protocol, Request, Sdk, SdkPackage, Source, Stacktrace, StringMap, TraceContext,
    User,
};
use crate::symbolicate;
use crate::time::{Time, parse_value, to_model};

/// The value of `user.ip_address` that asks for the IP of the HTTP client.
const AUTO_IP: [&str; 2] = ["{{auto}}", "{{ auto }}"];

/// Normalizes a Sentry event into the model. A missing or bad field gets
/// its default, so the result is always a valid event.
///
/// # Errors
///
/// Returns `NormalizeError::NotAnObject` when the input is not a JSON
/// object.
pub fn normalize(raw: &Value, received: &Received) -> Result<Event, NormalizeError> {
    let clean = super::without_nul(raw);
    let raw: &Value = &clean;
    let Value::Object(input) = raw else {
        return Err(NormalizeError::NotAnObject);
    };
    let get = |key: &str| input.get(key).filter(|value| !value.is_null());
    let legacy = |short: &str, long: &str| get(short).or_else(|| get(long));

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
        message: get("logentry")
            .or_else(|| legacy("message", "sentry.interfaces.Message"))
            .and_then(message),
        exception: legacy("exception", "sentry.interfaces.Exception").and_then(exceptions),
        stacktrace: legacy("stacktrace", "sentry.interfaces.Stacktrace").and_then(stacktrace),
        raw_stacktrace: None,
        breadcrumbs: get("breadcrumbs").and_then(|value| breadcrumbs(value, &timestamp)),
        user: legacy("user", "sentry.interfaces.User").and_then(|value| user(value, received.client_ip.as_deref())),
        request: legacy("request", "sentry.interfaces.Http").and_then(request),
        contexts: get("contexts").and_then(contexts),
        tags: get("tags").and_then(tags),
        extra: free_object(get("extra")),
        fingerprint: get("fingerprint").and_then(fingerprint),
        sdk: get("sdk").and_then(sdk),
        modules: string_map(get("modules")),
        debug_meta: get("debug_meta").and_then(debug_meta),
        source: Source {
            protocol: Protocol::Sentry,
            endpoint: received.endpoint,
        },
    };
    finish(&mut event);

    Ok(event)
}

pub(crate) fn message(value: &Value) -> Option<Message> {
    match value {
        Value::String(text) if !text.is_empty() => Some(Message {
            formatted: cut(text, MAX_MESSAGE_CHARS),
            message: None,
            params: None,
        }),
        Value::Object(map) => {
            let template = text(map.get("message"), MAX_MESSAGE_CHARS);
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

fn exceptions(value: &Value) -> Option<ExceptionList> {
    let items = match value {
        Value::Array(items) => items,
        Value::Object(map) => map.get("values")?.as_array()?,
        _ => return None,
    };
    let values = map_newest(items, MAX_EXCEPTIONS, exception);
    (!values.is_empty()).then_some(ExceptionList { values })
}

fn exception(value: &Value) -> Option<Exception> {
    let map = value.as_object()?;
    let ty = text(map.get("type"), MAX_EXCEPTION_TYPE_CHARS);
    let value = text(map.get("value"), MAX_MESSAGE_CHARS);
    if ty.is_none() && value.is_none() {
        return None;
    }
    Some(Exception {
        ty,
        value,
        module: text(map.get("module"), MAX_EXCEPTION_TYPE_CHARS),
        mechanism: map.get("mechanism").and_then(mechanism),
        stacktrace: map.get("stacktrace").and_then(stacktrace),
        raw_stacktrace: None,
    })
}

pub(crate) fn mechanism(value: &Value) -> Option<Mechanism> {
    let map = value.as_object()?;
    Some(Mechanism {
        ty: text(map.get("type"), MAX_MECHANISM_TYPE_CHARS)?,
        handled: boolean(map.get("handled")),
        synthetic: boolean(map.get("synthetic")),
        description: text(map.get("description"), MAX_MESSAGE_CHARS),
        source: text(map.get("source"), MAX_MECHANISM_TYPE_CHARS),
        exception_id: unsigned(map.get("exception_id")),
        parent_id: unsigned(map.get("parent_id")),
        data: free_object(map.get("data")),
    })
}

fn stacktrace(value: &Value) -> Option<Stacktrace> {
    let frames = map_frames(value.get("frames")?.as_array()?, frame);
    (!frames.is_empty()).then_some(Stacktrace { frames })
}

fn frame(map: &Map<String, Value>) -> Frame {
    let filename = text(map.get("filename"), MAX_PATH_CHARS);
    let abs_path = text(map.get("abs_path"), MAX_PATH_CHARS);
    let in_app = boolean(map.get("in_app")).unwrap_or_else(|| default_in_app(abs_path.as_deref(), filename.as_deref()));
    Frame {
        module: text(map.get("module"), MAX_SYMBOL_CHARS),
        function: text(map.get("function"), MAX_SYMBOL_CHARS),
        lineno: unsigned(map.get("lineno")),
        colno: unsigned(map.get("colno")),
        in_app,
        pre_context: pre_context(map.get("pre_context")),
        context_line: context_line(map.get("context_line")),
        post_context: post_context(map.get("post_context")),
        vars: free_object(map.get("vars")),
        filename,
        abs_path,
    }
}

/// The source map images of `debug_meta.images`: the type `sourcemap`, a `code_file` and a
/// `debug_id`. The other images (native, Apple, JVM) are not in the model.
fn debug_meta(value: &Value) -> Option<DebugMeta> {
    let images: Vec<DebugImage> = value
        .get("images")?
        .as_array()?
        .iter()
        .filter_map(|image| {
            let map = image.as_object()?;
            if map.get("type").and_then(Value::as_str) != Some(symbolicate::SOURCEMAP_IMAGE) {
                return None;
            }
            Some(DebugImage {
                ty: symbolicate::SOURCEMAP_IMAGE.to_owned(),
                code_file: text(map.get("code_file"), MAX_URL_CHARS)?,
                debug_id: symbolicate::debug_id(map.get("debug_id")?.as_str()?)?,
            })
        })
        .take(symbolicate::MAX_DEBUG_IMAGES)
        .collect();
    (!images.is_empty()).then_some(DebugMeta { images })
}

fn breadcrumbs(value: &Value, event_time: &Time) -> Option<Vec<Breadcrumb>> {
    let items = match value {
        Value::Array(items) => items,
        Value::Object(map) => map.get("values")?.as_array()?,
        _ => return None,
    };
    let crumbs = map_newest(items, MAX_BREADCRUMBS, |item| {
        let map = item.as_object()?;
        let time = map.get("timestamp").and_then(parse_value).unwrap_or(*event_time);
        Some(Breadcrumb {
            timestamp: to_model(&time),
            ty: text(map.get("type"), MAX_BREADCRUMB_TYPE_CHARS).unwrap_or_else(|| "default".into()),
            category: text(map.get("category"), MAX_BREADCRUMB_CATEGORY_CHARS),
            message: text(map.get("message"), MAX_BREADCRUMB_MESSAGE_CHARS),
            level: level(map.get("level")).unwrap_or(Level::Info),
            data: free_object(map.get("data")),
        })
    });
    (!crumbs.is_empty()).then_some(crumbs)
}

const USER_FIELDS: [&str; 6] = ["id", "email", "username", "name", "ip_address", "data"];

fn user(value: &Value, client_ip: Option<&str>) -> Option<User> {
    let map = value.as_object()?;
    let ip_address = match map.get("ip_address") {
        Some(Value::String(ip)) if AUTO_IP.contains(&ip.as_str()) => client_ip.map(str::to_owned),
        other => text(other, MAX_IP_ADDRESS_CHARS),
    };
    let mut data = match map.get("data") {
        Some(Value::Object(data)) => data.clone(),
        _ => Map::new(),
    };
    for (key, value) in map {
        if !USER_FIELDS.contains(&key.as_str()) && !value.is_null() {
            data.insert(key.clone(), value.clone());
        }
    }
    let user = User {
        id: text(map.get("id"), MAX_USER_ID_CHARS),
        email: text(map.get("email"), MAX_USER_EMAIL_CHARS),
        username: text(map.get("username"), MAX_USER_ID_CHARS),
        name: text(map.get("name"), MAX_USER_EMAIL_CHARS),
        ip_address,
        data: free_object(Some(&Value::Object(data))),
    };
    let empty = user.id.is_none()
        && user.email.is_none()
        && user.username.is_none()
        && user.name.is_none()
        && user.ip_address.is_none()
        && user.data.is_none();
    (!empty).then_some(user)
}

fn request(value: &Value) -> Option<Request> {
    let map = value.as_object()?;
    let given_query = map
        .get("query_string")
        .filter(|value| !value.is_null())
        .and_then(query_string);
    let (url, url_query) = match map.get("url") {
        Some(Value::String(url)) if !url.is_empty() => {
            let (url, query) = split_url(url);
            (Some(cut_owned(url, MAX_URL_CHARS)), query)
        }
        _ => (None, None),
    };
    let request = Request {
        method: method(map.get("method")),
        url,
        query_string: given_query.or_else(|| url_query.map(|q| cut_owned(q, MAX_URL_CHARS))),
        headers: map.get("headers").and_then(pairs_map),
        cookies: map.get("cookies").and_then(cookies),
        env: string_map(map.get("env")),
        data: map.get("data").and_then(request_body),
    };
    let empty = request.method.is_none()
        && request.url.is_none()
        && request.query_string.is_none()
        && request.headers.is_none()
        && request.cookies.is_none()
        && request.env.is_none()
        && request.data.is_none();
    (!empty).then_some(request)
}

/// An HTTP method in uppercase, with letters only.
pub(crate) fn method(value: Option<&Value>) -> Option<String> {
    let method = value?.as_str()?.to_ascii_uppercase();
    let valid = (1..=16).contains(&method.len()) && method.chars().all(|c| c.is_ascii_uppercase());
    valid.then_some(method)
}

/// A map of strings from an object or a list of `[name, value]` pairs. An
/// array value becomes one string joined with `, `, and two values of the
/// same name are joined with `, `.
pub(crate) fn pairs_map(value: &Value) -> Option<StringMap> {
    let mut result = StringMap::new();
    let mut add = |name: &str, value: &Value| {
        let text = match value {
            Value::Array(items) => items.iter().filter_map(scalar_string).collect::<Vec<_>>().join(", "),
            other => match scalar_string(other) {
                Some(text) => text,
                None => return,
            },
        };
        result
            .entry(name.to_owned())
            .and_modify(|existing| {
                existing.push_str(", ");
                existing.push_str(&text);
            })
            .or_insert(text);
    };
    match value {
        Value::Object(map) => {
            for (name, value) in map {
                add(name, value);
            }
        }
        Value::Array(items) => {
            for pair in items {
                if let Some([name, value]) = pair.as_array().map(Vec::as_slice)
                    && let Some(name) = name.as_str()
                {
                    add(name, value);
                }
            }
        }
        _ => return None,
    }
    (!result.is_empty()).then_some(result)
}

pub(crate) fn cookies(value: &Value) -> Option<StringMap> {
    match value {
        Value::String(text) => {
            let map: StringMap = text
                .split(';')
                .filter_map(|part| {
                    let (name, value) = part.split_once('=')?;
                    let name = name.trim();
                    (!name.is_empty()).then(|| (name.to_owned(), value.trim().to_owned()))
                })
                .collect();
            (!map.is_empty()).then_some(map)
        }
        other => pairs_map(other),
    }
}

fn contexts(value: &Value) -> Option<Contexts> {
    let contexts = context_map(value.as_object()?, &[]);
    (!is_empty(&contexts)).then_some(contexts)
}

/// Maps an object of contexts. `os`, `runtime`, `browser`, `device` and
/// `trace` get their typed fields. Each other object is a free context. The
/// names in `skip` and a context that is not an object are dropped.
pub(crate) fn context_map(map: &Map<String, Value>, skip: &[&str]) -> Contexts {
    let mut contexts = Contexts {
        os: None,
        runtime: None,
        browser: None,
        device: None,
        trace: None,
        other: BTreeMap::new(),
    };
    for (name, value) in map {
        let Value::Object(context) = value else {
            continue;
        };
        if skip.contains(&name.as_str()) {
            continue;
        }
        match name.as_str() {
            "os" => contexts.os = Some(named_context(context)),
            "runtime" => contexts.runtime = Some(named_context(context)),
            "browser" => contexts.browser = Some(named_context(context)),
            "device" => contexts.device = Some(device_context(context)),
            "trace" => contexts.trace = Some(trace_context(context)),
            _ => {
                contexts.other.insert(name.clone(), super::free_map(context));
            }
        }
    }
    contexts
}

/// True when the contexts have no context.
pub(crate) fn is_empty(contexts: &Contexts) -> bool {
    contexts.os.is_none()
        && contexts.runtime.is_none()
        && contexts.browser.is_none()
        && contexts.device.is_none()
        && contexts.trace.is_none()
        && contexts.other.is_empty()
}

/// The keys of a context that are not typed fields, as a free-form object.
fn rest(context: &Map<String, Value>, typed: &[&str]) -> Map<String, Value> {
    let rest: Map<String, Value> = context
        .iter()
        .filter(|(key, _)| !typed.contains(&key.as_str()))
        .map(|(key, value)| (key.clone(), value.clone()))
        .collect();
    super::free_map(&rest)
}

pub(crate) fn named_context(context: &Map<String, Value>) -> NamedContext {
    NamedContext {
        name: text(context.get("name"), MAX_CONTEXT_VALUE_CHARS),
        version: text(context.get("version"), MAX_CONTEXT_VALUE_CHARS),
        other: rest(context, &["name", "version"]),
    }
}

pub(crate) fn device_context(context: &Map<String, Value>) -> DeviceContext {
    let typed = ["name", "family", "model", "brand", "arch", "simulator"];
    DeviceContext {
        name: text(context.get("name"), MAX_CONTEXT_VALUE_CHARS),
        family: text(context.get("family"), MAX_CONTEXT_VALUE_CHARS),
        model: text(context.get("model"), MAX_CONTEXT_VALUE_CHARS),
        brand: text(context.get("brand"), MAX_CONTEXT_VALUE_CHARS),
        arch: text(context.get("arch"), MAX_CONTEXT_VALUE_CHARS),
        simulator: boolean(context.get("simulator")),
        other: rest(context, &typed),
    }
}

fn trace_context(context: &Map<String, Value>) -> TraceContext {
    let typed = ["trace_id", "span_id", "parent_span_id", "op", "status", "data"];
    TraceContext {
        trace_id: hex_id(context.get("trace_id"), 32),
        span_id: hex_id(context.get("span_id"), 16),
        parent_span_id: hex_id(context.get("parent_span_id"), 16),
        op: text(context.get("op"), MAX_CONTEXT_VALUE_CHARS),
        status: text(context.get("status"), MAX_CONTEXT_VALUE_CHARS),
        data: free_object(context.get("data")),
        other: rest(context, &typed),
    }
}

/// A trace or span id: lowercase hex of the correct length. Any other value
/// is dropped.
pub(crate) fn hex_id(value: Option<&Value>, length: usize) -> Option<String> {
    let id = value?.as_str()?.to_ascii_lowercase();
    (id.len() == length && id.chars().all(|c| c.is_ascii_hexdigit())).then_some(id)
}

pub(crate) fn tags(value: &Value) -> Option<StringMap> {
    let mut tags = StringMap::new();
    let mut add = |key: &str, value: &Value| {
        if key.is_empty() || key.chars().count() > MAX_TAG_KEY_CHARS {
            return;
        }
        if let Some(value) = scalar_string(value) {
            tags.insert(key.to_owned(), cut_owned(value, MAX_TAG_VALUE_CHARS));
        }
    };
    match value {
        Value::Object(map) => {
            for (key, value) in map {
                add(key, value);
            }
        }
        Value::Array(items) => {
            for pair in items {
                if let Some([key, value]) = pair.as_array().map(Vec::as_slice)
                    && let Some(key) = key.as_str()
                {
                    add(key, value);
                }
            }
        }
        _ => return None,
    }
    (!tags.is_empty()).then_some(tags)
}

pub(crate) fn fingerprint(value: &Value) -> Option<Vec<String>> {
    let parts: Vec<String> = match value {
        Value::Array(items) => items
            .iter()
            .filter_map(scalar_string)
            .map(|part| cut_owned(part, MAX_FINGERPRINT_PART_CHARS))
            .collect(),
        Value::String(text) if !text.is_empty() => vec![cut(text, MAX_FINGERPRINT_PART_CHARS)],
        _ => return None,
    };
    (!parts.is_empty()).then_some(parts)
}

pub(crate) fn sdk(value: &Value) -> Option<Sdk> {
    let map = value.as_object()?;
    let integrations = match map.get("integrations") {
        Some(Value::Array(items)) if !items.is_empty() => Some(
            items
                .iter()
                .filter_map(|item| item.as_str().map(str::to_owned))
                .collect(),
        ),
        _ => None,
    };
    let packages = match map.get("packages") {
        Some(Value::Array(items)) if !items.is_empty() => Some(
            items
                .iter()
                .filter_map(|item| {
                    Some(SdkPackage {
                        name: text(item.get("name"), MAX_SDK_PACKAGE_NAME_CHARS)?,
                        version: text(item.get("version"), MAX_SDK_VERSION_CHARS),
                    })
                })
                .collect(),
        ),
        _ => None,
    };
    Some(Sdk {
        name: text(map.get("name"), MAX_SDK_NAME_CHARS)?,
        version: text(map.get("version"), MAX_SDK_VERSION_CHARS),
        integrations,
        packages,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Endpoint;
    use serde_json::json;

    fn received() -> Received {
        Received {
            event_id: "7c9e6679-7425-44de-944b-e07fc1f90ae7".into(),
            received_at: crate::time::parse_text("2026-12-11T10:00:01Z").unwrap(),
            client_ip: Some("203.0.113.9".into()),
            endpoint: Endpoint::Store,
        }
    }

    #[test]
    fn a_message_string_becomes_formatted() {
        let event = normalize(&json!({"message": "Hello"}), &received()).unwrap();
        assert_eq!(event.message.unwrap().formatted, "Hello");
        assert_eq!(event.level, Level::Error);
        assert_eq!(event.platform, "other");
        assert_eq!(event.timestamp, "2026-12-11T10:00:01.000000Z");
    }

    #[test]
    fn logentry_wins_over_message() {
        let event = normalize(
            &json!({"message": "old", "logentry": {"message": "Retry %s", "params": [3]}}),
            &received(),
        )
        .unwrap();
        let message = event.message.unwrap();
        assert_eq!(message.formatted, "Retry %s");
        assert_eq!(message.message.as_deref(), Some("Retry %s"));
        assert_eq!(message.params, Some(vec![json!(3)]));
    }

    #[test]
    fn an_event_with_nothing_is_unlabeled() {
        let event = normalize(&json!({}), &received()).unwrap();
        assert_eq!(event.message.unwrap().formatted, "<unlabeled event>");
    }

    #[test]
    fn legacy_keys_map_to_the_short_keys() {
        let event = normalize(
            &json!({
                "sentry.interfaces.Exception": [{"type": "E", "value": "v"}],
                "sentry.interfaces.User": {"id": 7},
            }),
            &received(),
        )
        .unwrap();
        assert_eq!(event.exception.unwrap().values[0].ty.as_deref(), Some("E"));
        assert_eq!(event.user.unwrap().id.as_deref(), Some("7"));
    }

    #[test]
    fn request_rules() {
        let event = normalize(
            &json!({"request": {
                "method": "post",
                "url": "https://example.com/a?x=1#frag",
                "headers": [["Accept", "a"], ["Accept", "b"], ["X-List", ["1", "2"]]],
                "cookies": "a=1; b=2",
            }}),
            &received(),
        )
        .unwrap();
        let request = event.request.unwrap();
        assert_eq!(request.method.as_deref(), Some("POST"));
        assert_eq!(request.url.as_deref(), Some("https://example.com/a"));
        assert_eq!(request.query_string.as_deref(), Some("x=1"));
        let headers = request.headers.unwrap();
        assert_eq!(headers["Accept"], "a, b");
        assert_eq!(headers["X-List"], "1, 2");
        let cookies = request.cookies.unwrap();
        assert_eq!(cookies["a"], "1");
        assert_eq!(cookies["b"], "2");
    }

    #[test]
    fn a_given_query_string_wins_over_the_url() {
        let event = normalize(
            &json!({"request": {"url": "https://example.com/a?x=1", "query_string": {"y": "2"}}}),
            &received(),
        )
        .unwrap();
        let request = event.request.unwrap();
        assert_eq!(request.url.as_deref(), Some("https://example.com/a"));
        assert_eq!(request.query_string.as_deref(), Some("y=2"));
    }

    #[test]
    fn tags_and_trace_ids() {
        let event = normalize(
            &json!({
                "tags": [["a", 1], ["b", true], [&"k".repeat(65), "dropped"]],
                "contexts": {"trace": {"trace_id": "ABCDEF0123456789ABCDEF0123456789", "span_id": "xyz"}, "bad": 1},
            }),
            &received(),
        )
        .unwrap();
        let tags = event.tags.unwrap();
        assert_eq!(tags.len(), 2);
        assert_eq!(tags["a"], "1");
        let contexts = event.contexts.unwrap();
        let trace = contexts.trace.unwrap();
        assert_eq!(trace.trace_id.as_deref(), Some("abcdef0123456789abcdef0123456789"));
        assert!(trace.span_id.is_none());
        assert!(contexts.other.is_empty());
    }

    #[test]
    fn the_auto_ip_becomes_the_client_ip() {
        let event = normalize(
            &json!({"user": {"ip_address": "{{auto}}", "segment": "pro"}}),
            &received(),
        )
        .unwrap();
        let user = event.user.unwrap();
        assert_eq!(user.ip_address.as_deref(), Some("203.0.113.9"));
        assert_eq!(user.data.unwrap()["segment"], "pro");
    }

    #[test]
    fn a_time_out_of_range_becomes_the_received_time() {
        for timestamp in [
            json!("+262142-12-31T23:59:59.9999999"),
            json!("+10000-01-01T00:00:00Z"),
            json!(1.0e15),
        ] {
            let event = normalize(
                &json!({"timestamp": timestamp, "breadcrumbs": [{"timestamp": timestamp, "message": "m"}]}),
                &received(),
            )
            .unwrap();
            assert_eq!(event.timestamp, "2026-12-11T10:00:01.000000Z", "{timestamp}");
            assert_eq!(event.breadcrumbs.unwrap()[0].timestamp, "2026-12-11T10:00:01.000000Z");
        }
    }
}
