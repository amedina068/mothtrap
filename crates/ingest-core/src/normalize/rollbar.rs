//! The Rollbar input: the item of `POST /api/1/item/`. `docs/event-model.md`,
//! "The Rollbar input", gives the rules.

use std::collections::BTreeMap;

use serde_json::{Map, Value};

use super::sentry::{fingerprint, method, pairs_map};
use super::{
    NormalizeError, Received, context_line, cut, cut_owned, default_in_app, finish, free_map, free_object, level,
    map_frames, map_newest, post_context, pre_context, query_string, request_body, scalar_string, split_url, text,
    unsigned,
};
use crate::limits::{
    MAX_BREADCRUMB_CATEGORY_CHARS, MAX_BREADCRUMB_MESSAGE_CHARS, MAX_BREADCRUMBS, MAX_CONTEXT_VALUE_CHARS,
    MAX_ENVIRONMENT_CHARS, MAX_EXCEPTION_TYPE_CHARS, MAX_EXCEPTIONS, MAX_IP_ADDRESS_CHARS, MAX_MESSAGE_CHARS,
    MAX_PATH_CHARS, MAX_RELEASE_CHARS, MAX_SDK_NAME_CHARS, MAX_SDK_VERSION_CHARS, MAX_SERVER_NAME_CHARS,
    MAX_SYMBOL_CHARS, MAX_TRANSACTION_CHARS, MAX_URL_CHARS, MAX_USER_EMAIL_CHARS, MAX_USER_ID_CHARS,
};
use crate::model::{
    Breadcrumb, Contexts, Event, Exception, ExceptionList, Frame, Level, Mechanism, Message, NamedContext, Protocol,
    Request, Sdk, Source, Stacktrace, User,
};
use crate::time::{Time, from_unix_millis, parse_value, to_model};

/// The value of `request.user_ip` that asks for the IP of the HTTP client.
const REMOTE_IP: &str = "$remote_ip";

/// Normalizes a Rollbar item into the model. A missing or bad field gets
/// its default, so the result is always a valid event.
///
/// # Errors
///
/// Returns `NormalizeError::NoData` when the item has no `data` object.
pub fn normalize(raw: &Value, received: &Received) -> Result<Event, NormalizeError> {
    let clean = super::without_nul(raw);
    let raw: &Value = &clean;
    let Some(Value::Object(data)) = raw.get("data") else {
        return Err(NormalizeError::NoData);
    };
    let get = |key: &str| data.get(key).filter(|value| !value.is_null());
    let body = get("body").and_then(Value::as_object);
    let body_get = |key: &str| body.and_then(|b| b.get(key)).filter(|v| !v.is_null());

    let timestamp = get("timestamp").and_then(parse_value).unwrap_or(received.received_at);
    let message_body = body_get("message");
    let default_level = if message_body.is_some() {
        Level::Info
    } else {
        Level::Error
    };

    let (platform, runtime) = language(get("language"), data);
    let server = get("server").and_then(Value::as_object);
    let client = get("client").and_then(Value::as_object);
    // The project folder on the server. The frames show their paths relative to it.
    let root = server
        .and_then(|s| s.get("root"))
        .and_then(Value::as_str)
        .map(|root| root.trim_end_matches('/'))
        .filter(|root| !root.is_empty());

    let release = text(get("code_version"), MAX_RELEASE_CHARS)
        .or_else(|| text(server.and_then(|s| s.get("code_version")), MAX_RELEASE_CHARS))
        .or_else(|| {
            text(
                client
                    .and_then(|c| c.get("javascript"))
                    .and_then(|j| j.get("code_version")),
                MAX_RELEASE_CHARS,
            )
        });

    // The exception, the message and the extra data of the body.
    let mut extra = match get("custom") {
        Some(Value::Object(custom)) => custom.clone(),
        _ => Map::new(),
    };
    let mut exceptions: Vec<Exception> = Vec::new();
    let mut message = None;
    let mut crash_report = None;
    if let Some(trace) = body_get("trace") {
        exceptions.extend(trace_value(trace, root));
    } else if let Some(Value::Array(chain)) = body_get("trace_chain") {
        // The chain is newest first. The model keeps the newest values, oldest first.
        exceptions.extend(
            chain
                .iter()
                .filter_map(|trace| trace_value(trace, root))
                .take(MAX_EXCEPTIONS),
        );
        exceptions.reverse();
    } else if let Some(Value::Object(body_message)) = message_body {
        message = text(body_message.get("body"), MAX_MESSAGE_CHARS).map(|formatted| Message {
            formatted,
            message: None,
            params: None,
        });
        for (key, value) in body_message {
            if key != "body" {
                extra.insert(key.clone(), value.clone());
            }
        }
    } else if let Some(raw) = body_get("crash_report").and_then(|c| c.get("raw"))
        && let Some(raw) = raw.as_str()
    {
        let first_line = raw.lines().next().unwrap_or_default();
        exceptions.push(Exception {
            ty: Some("CrashReport".into()),
            value: (!first_line.is_empty()).then(|| cut(first_line, MAX_MESSAGE_CHARS)),
            module: None,
            mechanism: None,
            stacktrace: None,
            raw_stacktrace: None,
        });
        crash_report = Some(raw.to_owned());
    }
    let mut extra = free_map(&extra);
    // The crash report keeps its full text.
    if let Some(raw) = crash_report {
        extra.insert("crash_report".into(), Value::String(raw));
    }

    // The contexts.
    let mut contexts = Contexts {
        os: None,
        runtime,
        browser: None,
        device: None,
        trace: None,
        other: BTreeMap::new(),
    };
    if let Some(server) = server {
        let rest: Map<String, Value> = server
            .iter()
            .filter(|(key, _)| key.as_str() != "host")
            .map(|(key, value)| (key.clone(), value.clone()))
            .collect();
        if !rest.is_empty() {
            contexts.other.insert("server".into(), free_map(&rest));
        }
    }
    if let Some(client) = client
        && !client.is_empty()
    {
        contexts.other.insert("client".into(), free_map(client));
    }
    let mut rollbar = Map::new();
    for key in ["platform", "framework", "title"] {
        if let Some(value) = get(key) {
            rollbar.insert(key.into(), value.clone());
        }
    }
    if !rollbar.is_empty() {
        contexts.other.insert("rollbar".into(), free_map(&rollbar));
    }
    let has_contexts = contexts.runtime.is_some() || !contexts.other.is_empty();

    let request_value = get("request").and_then(Value::as_object);
    let browser = client
        .and_then(|c| c.get("javascript"))
        .and_then(|j| j.get("browser"))
        .and_then(Value::as_str);

    let mut event = Event {
        event_id: received.event_id.clone(),
        timestamp: to_model(&timestamp),
        received_at: to_model(&received.received_at),
        platform,
        level: level(get("level")).unwrap_or(default_level),
        logger: None,
        transaction: text(get("context"), MAX_TRANSACTION_CHARS),
        server_name: text(server.and_then(|s| s.get("host")), MAX_SERVER_NAME_CHARS),
        release,
        dist: None,
        environment: text(get("environment"), MAX_ENVIRONMENT_CHARS),
        message,
        exception: (!exceptions.is_empty()).then_some(ExceptionList { values: exceptions }),
        stacktrace: None,
        raw_stacktrace: None,
        breadcrumbs: match body_get("telemetry") {
            Some(Value::Array(items)) => telemetry(items, &timestamp),
            _ => None,
        },
        user: user(
            get("person"),
            request_value.and_then(|r| r.get("user_ip")),
            received.client_ip.as_deref(),
        ),
        request: request(request_value, browser),
        contexts: has_contexts.then_some(contexts),
        tags: None,
        extra: (!extra.is_empty()).then_some(extra),
        fingerprint: get("fingerprint").and_then(fingerprint),
        sdk: get("notifier").and_then(|notifier| {
            Some(Sdk {
                name: text(notifier.get("name"), MAX_SDK_NAME_CHARS)?,
                version: text(notifier.get("version"), MAX_SDK_VERSION_CHARS),
                integrations: None,
                packages: None,
            })
        }),
        modules: None,
        debug_meta: None,
        source: Source {
            protocol: Protocol::Rollbar,
            endpoint: received.endpoint,
        },
    };
    finish(&mut event);

    Ok(event)
}

/// "Rollbar language": the platform and the runtime context.
fn language(value: Option<&Value>, data: &Map<String, Value>) -> (String, Option<NamedContext>) {
    let Some(language) = value.and_then(Value::as_str) else {
        return ("other".into(), None);
    };
    let mut words = language.split_whitespace();
    let Some(name) = words.next().map(str::to_ascii_lowercase) else {
        return ("other".into(), None);
    };
    let runtime = words.next().map(|version| NamedContext {
        name: Some(cut(&name, MAX_CONTEXT_VALUE_CHARS)),
        version: Some(cut(version, MAX_CONTEXT_VALUE_CHARS)),
        other: Map::new(),
    });
    let platform = match name.as_str() {
        "javascript" => {
            let browser = data.get("client").is_some_and(|c| !c.is_null())
                || data.get("platform").and_then(Value::as_str) == Some("browser");
            if browser { "javascript" } else { "node" }
        }
        "python" | "php" | "ruby" | "java" | "go" => name.as_str(),
        _ => "other",
    };
    (platform.to_owned(), runtime)
}

fn trace_value(trace: &Value, root: Option<&str>) -> Option<Exception> {
    let trace = trace.as_object()?;
    let exception = trace.get("exception").and_then(Value::as_object);
    let ty = text(exception.and_then(|e| e.get("class")), MAX_EXCEPTION_TYPE_CHARS);
    let value = text(exception.and_then(|e| e.get("message")), MAX_MESSAGE_CHARS);
    if ty.is_none() && value.is_none() {
        return None;
    }
    let frames: Vec<Frame> = match trace.get("frames") {
        Some(Value::Array(frames)) => map_frames(frames, |map| frame(map, root)),
        _ => Vec::new(),
    };
    Some(Exception {
        ty,
        value,
        module: None,
        mechanism: text(exception.and_then(|e| e.get("description")), MAX_MESSAGE_CHARS).map(|description| Mechanism {
            ty: "rollbar".into(),
            handled: None,
            synthetic: None,
            description: Some(description),
            source: None,
            exception_id: None,
            parent_id: None,
            data: None,
        }),
        stacktrace: (!frames.is_empty()).then_some(Stacktrace { frames }),
        raw_stacktrace: None,
    })
}

/// One frame. `filename` is the path relative to `server.root`, and `abs_path` keeps the path
/// that the SDK sent. A path outside the root stays as it is.
fn frame(map: &Map<String, Value>, root: Option<&str>) -> Frame {
    let abs_path = text(map.get("filename"), MAX_PATH_CHARS);
    let filename = abs_path.as_deref().map(|path| relative_to(path, root).to_owned());
    let context = map.get("context").and_then(Value::as_object);
    Frame {
        in_app: default_in_app(abs_path.as_deref(), None),
        abs_path,
        module: text(map.get("class_name"), MAX_SYMBOL_CHARS),
        function: text(map.get("method"), MAX_SYMBOL_CHARS),
        lineno: unsigned(map.get("lineno")),
        colno: unsigned(map.get("colno")),
        pre_context: pre_context(context.and_then(|c| c.get("pre"))),
        context_line: context_line(map.get("code")),
        post_context: post_context(context.and_then(|c| c.get("post"))),
        vars: free_object(map.get("locals")),
        filename,
    }
}

/// `path` with no `root/` prefix.
fn relative_to<'a>(path: &'a str, root: Option<&str>) -> &'a str {
    root.and_then(|root| path.strip_prefix(root))
        .and_then(|rest| rest.strip_prefix('/'))
        .filter(|rest| !rest.is_empty())
        .unwrap_or(path)
}

/// The notifier name of rollbar-php. rollbar-laravel sends with rollbar-php.
const ROLLBAR_PHP: &str = "rollbar-php";

/// True when rollbar-php sent the event to the Rollbar route. rollbar-php names each frame with the
/// function that its line calls.
pub fn is_rollbar_php(event: &Event) -> bool {
    event.source.protocol == Protocol::Rollbar && event.sdk.as_ref().is_some_and(|sdk| sdk.name == ROLLBAR_PHP)
}

/// rollbar-php names each frame with the function that its line calls, as a PHP backtrace does.
/// The issue page needs the function that holds the line. So the name of each frame moves to the
/// next newer frame, as the Sentry PHP SDK does it: the oldest frame gets no name, and the frame of
/// the throw gets the function that threw. Returns true when the event is a rollbar-php event.
///
/// The worker calls this after the grouping. The fingerprint reads the names as rollbar-php sends
/// them, so the events of an issue that exists still join it.
pub fn name_php_frames(event: &mut Event) -> bool {
    if !is_rollbar_php(event) {
        return false;
    }
    for exception in event.exception.iter_mut().flat_map(|list| list.values.iter_mut()) {
        let Some(stacktrace) = exception.stacktrace.as_mut() else {
            continue;
        };
        let mut caller = None;
        for frame in &mut stacktrace.frames {
            let called = frame.function.take();
            frame.function = caller;
            caller = called;
        }
    }
    true
}

fn telemetry(items: &[Value], event_time: &Time) -> Option<Vec<Breadcrumb>> {
    let crumbs = map_newest(items, MAX_BREADCRUMBS, |item| {
        let item = item.as_object()?;
        let rollbar_type = item.get("type").and_then(Value::as_str).unwrap_or("manual");
        let mut body = match item.get("body") {
            Some(Value::Object(body)) => body.clone(),
            _ => Map::new(),
        };
        let take =
            |body: &mut Map<String, Value>, key: &str| body.shift_remove(key).and_then(|value| scalar_string(&value));
        let (ty, category, message) = match rollbar_type {
            "log" => ("default", Some("console".to_owned()), take(&mut body, "message")),
            "network" => ("http", take(&mut body, "subtype"), None),
            "dom" => {
                let subtype = take(&mut body, "subtype");
                let element = take(&mut body, "element");
                (
                    "default",
                    Some(subtype.map_or_else(|| "ui".into(), |s| format!("ui.{s}"))),
                    element,
                )
            }
            "navigation" => ("navigation", Some("navigation".to_owned()), None),
            "error" => ("error", Some("error".to_owned()), take(&mut body, "message")),
            // `Rollbar::log` and the telemetry of rollbar-php put the text in `body.message`.
            "manual" => ("default", Some("manual".to_owned()), take(&mut body, "message")),
            other => ("default", Some(other.to_owned()), None),
        };
        let time = item
            .get("timestamp_ms")
            .and_then(Value::as_f64)
            .and_then(from_unix_millis)
            .unwrap_or(*event_time);
        Some(Breadcrumb {
            timestamp: to_model(&time),
            ty: ty.into(),
            category: category.map(|c| cut_owned(c, MAX_BREADCRUMB_CATEGORY_CHARS)),
            message: message.map(|m| cut_owned(m, MAX_BREADCRUMB_MESSAGE_CHARS)),
            level: level(item.get("level")).unwrap_or(Level::Info),
            data: (!body.is_empty()).then(|| free_map(&body)),
        })
    });
    (!crumbs.is_empty()).then_some(crumbs)
}

fn user(person: Option<&Value>, user_ip: Option<&Value>, client_ip: Option<&str>) -> Option<User> {
    let person = person.and_then(Value::as_object);
    let ip_address = match user_ip {
        Some(Value::String(ip)) if ip == REMOTE_IP => client_ip.map(str::to_owned),
        other => text(other, MAX_IP_ADDRESS_CHARS),
    };
    let user = User {
        id: text(person.and_then(|p| p.get("id")), MAX_USER_ID_CHARS),
        email: text(person.and_then(|p| p.get("email")), MAX_USER_EMAIL_CHARS),
        username: text(person.and_then(|p| p.get("username")), MAX_USER_ID_CHARS),
        name: None,
        ip_address,
        data: None,
    };
    let empty = user.id.is_none() && user.email.is_none() && user.username.is_none() && user.ip_address.is_none();
    (!empty).then_some(user)
}

fn is_empty(value: &Value) -> bool {
    match value {
        Value::Null => true,
        Value::Object(map) => map.is_empty(),
        Value::Array(items) => items.is_empty(),
        Value::String(text) => text.is_empty(),
        _ => false,
    }
}

fn request(request: Option<&Map<String, Value>>, browser: Option<&str>) -> Option<Request> {
    let empty_map = Map::new();
    let map = request.unwrap_or(&empty_map);
    let (url, url_query) = match map.get("url") {
        Some(Value::String(url)) if !url.is_empty() => {
            let (url, query) = split_url(url);
            (Some(cut_owned(url, MAX_URL_CHARS)), query)
        }
        _ => (None, None),
    };
    let given_query = map
        .get("query_string")
        .filter(|value| !value.is_null())
        .and_then(query_string);
    let query = given_query
        .or_else(|| url_query.map(|q| cut_owned(q, MAX_URL_CHARS)))
        .or_else(|| map.get("GET").filter(|value| !is_empty(value)).and_then(query_string));
    let data = match map.get("POST") {
        Some(post) if !is_empty(post) => request_body(post),
        _ => map.get("body").filter(|body| !is_empty(body)).and_then(request_body),
    };
    let mut headers = map.get("headers").and_then(pairs_map);
    if let Some(browser) = browser {
        let has_agent = headers
            .as_ref()
            .is_some_and(|h| h.keys().any(|k| k.eq_ignore_ascii_case("user-agent")));
        if !has_agent {
            headers
                .get_or_insert_with(Default::default)
                .insert("User-Agent".into(), browser.to_owned());
        }
    }
    let request = Request {
        method: method(map.get("method")),
        url,
        query_string: query,
        headers,
        cookies: None,
        env: None,
        data,
    };
    let empty = request.method.is_none()
        && request.url.is_none()
        && request.query_string.is_none()
        && request.headers.is_none()
        && request.data.is_none();
    (!empty).then_some(request)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Endpoint;
    use serde_json::json;

    fn received() -> Received {
        Received {
            event_id: "e1f2a3b4-c5d6-4e7f-8a9b-0c1d2e3f4a5b".into(),
            received_at: crate::time::parse_text("2026-12-11T03:00:12.09Z").unwrap(),
            client_ip: Some("192.0.2.1".into()),
            endpoint: Endpoint::Item,
        }
    }

    #[test]
    fn a_message_item_matches_the_fixture() {
        let item = json!({"data": {
            "timestamp": 1_796_958_012,
            "environment": "production",
            "language": "php",
            "platform": "Linux",
            "framework": "laravel",
            "code_version": "2026.12.1",
            "fingerprint": "nightly-export",
            "server": {"host": "cron-1", "root": "/var/www/html", "argv": ["artisan", "export:nightly"]},
            "notifier": {"name": "rollbar-php", "version": "4.1.3"},
            "body": {"message": {"body": "Nightly export finished with 3 skipped rows", "rows_skipped": 3}},
            "custom": {"file": "exports/2026-12-11.csv"}
        }});
        let event = normalize(&item, &received()).unwrap();
        let expected: Value =
            serde_json::from_str(include_str!("../../../../tests/fixtures/events/rollbar-message.json")).unwrap();
        assert_eq!(serde_json::to_value(&event).unwrap(), expected);
    }

    #[test]
    fn a_crash_report_becomes_an_exception() {
        let item = json!({"data": {"body": {"crash_report": {"raw": "SIGSEGV in main\nframe 1"}}}});
        let event = normalize(&item, &received()).unwrap();
        let value = &event.exception.unwrap().values[0];
        assert_eq!(value.ty.as_deref(), Some("CrashReport"));
        assert_eq!(value.value.as_deref(), Some("SIGSEGV in main"));
        assert_eq!(event.extra.unwrap()["crash_report"], "SIGSEGV in main\nframe 1");
    }

    #[test]
    fn javascript_without_a_client_is_node() {
        let item = json!({"data": {"language": "javascript", "body": {"message": {"body": "x"}}}});
        let event = normalize(&item, &received()).unwrap();
        assert_eq!(event.platform, "node");
        assert_eq!(event.level, Level::Info);
    }

    #[test]
    fn a_path_under_the_server_root_becomes_relative() {
        assert_eq!(
            relative_to("/var/www/app/routes/web.php", Some("/var/www/app")),
            "routes/web.php"
        );
        // A path outside the root, or the root itself, stays.
        assert_eq!(
            relative_to("/usr/lib/php/x.php", Some("/var/www/app")),
            "/usr/lib/php/x.php"
        );
        assert_eq!(
            relative_to("/var/www/application/x.php", Some("/var/www/app")),
            "/var/www/application/x.php"
        );
        assert_eq!(relative_to("/var/www/app", Some("/var/www/app")), "/var/www/app");
        assert_eq!(relative_to("/var/www/app/x.php", None), "/var/www/app/x.php");
    }

    #[test]
    fn the_frames_keep_the_absolute_path() {
        let item = json!({"data": {
            "server": {"root": "/srv/app/"},
            "body": {"trace": {
                "exception": {"class": "E", "message": "m"},
                "frames": [
                    {"filename": "/srv/app/vendor/lib/a.php", "lineno": 1},
                    {"filename": "/srv/app/app/b.php", "lineno": 2}
                ]
            }}
        }});
        let event = normalize(&item, &received()).unwrap();
        let frames = &event.exception.unwrap().values[0].stacktrace.clone().unwrap().frames;
        assert_eq!(frames[0].filename.as_deref(), Some("vendor/lib/a.php"));
        assert!(!frames[0].in_app);
        assert_eq!(frames[1].filename.as_deref(), Some("app/b.php"));
        assert_eq!(frames[1].abs_path.as_deref(), Some("/srv/app/app/b.php"));
        assert!(frames[1].in_app);
    }

    fn php_item(notifier: &str) -> Value {
        json!({"data": {
            "notifier": {"name": notifier},
            "body": {"trace": {
                "exception": {"class": "E", "message": "m"},
                "frames": [
                    {"filename": "/app/index.php", "lineno": 3, "method": "run"},
                    {"filename": "/app/run.php", "lineno": 9, "method": "charge"},
                    {"filename": "/app/charge.php", "lineno": 4}
                ]
            }}
        }})
    }

    fn functions(event: &Event) -> Vec<Option<String>> {
        event.exception.as_ref().unwrap().values[0]
            .stacktrace
            .as_ref()
            .unwrap()
            .frames
            .iter()
            .map(|frame| frame.function.clone())
            .collect()
    }

    #[test]
    fn the_names_of_rollbar_php_frames_move_to_the_next_newer_frame() {
        let mut event = normalize(&php_item("rollbar-php"), &received()).unwrap();
        assert!(name_php_frames(&mut event));
        assert_eq!(functions(&event), [None, Some("run".into()), Some("charge".into())]);

        // Another notifier keeps its names.
        let mut event = normalize(&php_item("pyrollbar"), &received()).unwrap();
        assert!(!name_php_frames(&mut event));
        assert_eq!(functions(&event), [Some("run".into()), Some("charge".into()), None]);
    }

    #[test]
    fn a_manual_telemetry_item_has_its_message() {
        let item = json!({"data": {"body": {
            "message": {"body": "x"},
            "telemetry": [{"type": "manual", "level": "warning", "body": {"message": "Slow answer", "ms": 4200}}]
        }}});
        let event = normalize(&item, &received()).unwrap();
        let crumb = &event.breadcrumbs.unwrap()[0];
        assert_eq!(crumb.category.as_deref(), Some("manual"));
        assert_eq!(crumb.message.as_deref(), Some("Slow answer"));
        assert_eq!(crumb.level, Level::Warning);
        assert_eq!(crumb.data.as_ref().unwrap()["ms"], 4200);
    }

    #[test]
    fn an_item_with_no_data_is_an_error() {
        assert_eq!(
            normalize(&json!({"body": {}}), &received()),
            Err(NormalizeError::NoData)
        );
    }
}
