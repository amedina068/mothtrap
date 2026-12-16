//! The Rollbar input: the item of `POST /api/1/item/`. `docs/event-model.md`,
//! "The Rollbar input", gives the rules.

use serde_json::{Map, Value};

use super::sentry::{fingerprint, method, pairs_map};
use super::{
    NormalizeError, Received, context_line, context_lines, cut, default_in_app, finish, free_map, free_object, level,
    limit_breadcrumbs, limit_exceptions, limit_frames, query_string, request_body, scalar_string, split_url, text,
    unsigned,
};
use crate::limits::{MAX_ENVIRONMENT_CHARS, MAX_MESSAGE_CHARS, MAX_RELEASE_CHARS};
use crate::model::{
    Breadcrumb, Contexts, Event, Exception, ExceptionList, Frame, Level, Mechanism, Message, NamedContext, Protocol,
    Request, Sdk, Source, Stacktrace, User,
};
use crate::time::{Time, from_unix_millis, parse_value, to_model};

/// The value of `request.user_ip` that asks for the IP of the HTTP client.
const REMOTE_IP: &str = "$remote_ip";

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
        exceptions.extend(chain.iter().rev().filter_map(|trace| trace_value(trace, root)));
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
        });
        crash_report = Some(raw.to_string());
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
        other: Default::default(),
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
        transaction: text(get("context"), 200),
        server_name: text(server.and_then(|s| s.get("host")), 256),
        release,
        dist: None,
        environment: text(get("environment"), MAX_ENVIRONMENT_CHARS),
        message,
        exception: (!exceptions.is_empty()).then(|| ExceptionList {
            values: limit_exceptions(exceptions),
        }),
        stacktrace: None,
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
                name: text(notifier.get("name"), 128)?,
                version: text(notifier.get("version"), 64),
                integrations: None,
                packages: None,
            })
        }),
        modules: None,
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
        name: Some(cut(&name, 256)),
        version: Some(cut(version, 256)),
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
    (platform.to_string(), runtime)
}

fn trace_value(trace: &Value, root: Option<&str>) -> Option<Exception> {
    let trace = trace.as_object()?;
    let exception = trace.get("exception").and_then(Value::as_object);
    let ty = text(exception.and_then(|e| e.get("class")), 256);
    let value = text(exception.and_then(|e| e.get("message")), MAX_MESSAGE_CHARS);
    if ty.is_none() && value.is_none() {
        return None;
    }
    let frames: Vec<Frame> = match trace.get("frames") {
        Some(Value::Array(frames)) => frames.iter().filter_map(|value| frame(value, root)).collect(),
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
        stacktrace: (!frames.is_empty()).then(|| Stacktrace {
            frames: limit_frames(frames),
        }),
    })
}

/// One frame. `filename` is the path relative to `server.root`, and `abs_path` keeps the path
/// that the SDK sent. A path outside the root stays as it is.
fn frame(value: &Value, root: Option<&str>) -> Option<Frame> {
    let map = value.as_object()?;
    let abs_path = text(map.get("filename"), 1024);
    let filename = abs_path.as_deref().map(|path| relative_to(path, root).to_owned());
    let context = map.get("context").and_then(Value::as_object);
    Some(Frame {
        in_app: default_in_app(abs_path.as_deref(), None),
        abs_path,
        module: text(map.get("class_name"), 256),
        function: text(map.get("method"), 256),
        lineno: unsigned(map.get("lineno")),
        colno: unsigned(map.get("colno")),
        pre_context: context_lines(context.and_then(|c| c.get("pre")), true),
        context_line: context_line(map.get("code")),
        post_context: context_lines(context.and_then(|c| c.get("post")), false),
        vars: free_object(map.get("locals")),
        filename,
    })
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

/// rollbar-php names each frame with the function that its line calls, as a PHP backtrace does.
/// The issue page needs the function that holds the line. So the name of each frame moves to the
/// next newer frame, as the Sentry PHP SDK does it: the oldest frame gets no name, and the frame of
/// the throw gets the function that threw. Returns true when the event is a rollbar-php event.
///
/// The worker calls this after the grouping. The fingerprint reads the names as rollbar-php sends
/// them, so the events of an issue that exists still join it.
pub fn name_php_frames(event: &mut Event) -> bool {
    let from_rollbar_php =
        event.source.protocol == Protocol::Rollbar && event.sdk.as_ref().is_some_and(|sdk| sdk.name == ROLLBAR_PHP);
    if !from_rollbar_php {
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
    let crumbs: Vec<Breadcrumb> = items
        .iter()
        .filter_map(|item| {
            let item = item.as_object()?;
            let rollbar_type = item.get("type").and_then(Value::as_str).unwrap_or("manual");
            let mut body = match item.get("body") {
                Some(Value::Object(body)) => body.clone(),
                _ => Map::new(),
            };
            let take = |body: &mut Map<String, Value>, key: &str| {
                body.shift_remove(key).and_then(|value| scalar_string(&value))
            };
            let (ty, category, message) = match rollbar_type {
                "log" => ("default", Some("console".to_string()), take(&mut body, "message")),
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
                "navigation" => ("navigation", Some("navigation".to_string()), None),
                "error" => ("error", Some("error".to_string()), take(&mut body, "message")),
                // `Rollbar::log` and the telemetry of rollbar-php put the text in `body.message`.
                "manual" => ("default", Some("manual".to_string()), take(&mut body, "message")),
                other => ("default", Some(other.to_string()), None),
            };
            let time = item
                .get("timestamp_ms")
                .and_then(Value::as_f64)
                .and_then(from_unix_millis)
                .unwrap_or(*event_time);
            Some(Breadcrumb {
                timestamp: to_model(&time),
                ty: ty.into(),
                category: category.map(|c| cut(&c, 64)),
                message: message.map(|m| cut(&m, 1024)),
                level: level(item.get("level")).unwrap_or(Level::Info),
                data: (!body.is_empty()).then(|| free_map(&body)),
            })
        })
        .collect();
    (!crumbs.is_empty()).then(|| limit_breadcrumbs(crumbs))
}

fn user(person: Option<&Value>, user_ip: Option<&Value>, client_ip: Option<&str>) -> Option<User> {
    let person = person.and_then(Value::as_object);
    let ip_address = match user_ip {
        Some(Value::String(ip)) if ip == REMOTE_IP => client_ip.map(str::to_string),
        other => text(other, 45),
    };
    let user = User {
        id: text(person.and_then(|p| p.get("id")), 128),
        email: text(person.and_then(|p| p.get("email")), 256),
        username: text(person.and_then(|p| p.get("username")), 128),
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
            (Some(cut(&url, 2048)), query)
        }
        _ => (None, None),
    };
    let given_query = map
        .get("query_string")
        .filter(|value| !value.is_null())
        .and_then(query_string);
    let query = given_query
        .or_else(|| url_query.map(|q| cut(&q, 2048)))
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
                .insert("User-Agent".into(), browser.to_string());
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
            "timestamp": 1796958012,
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
