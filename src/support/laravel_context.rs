//! The Laravel facts of an event: the HTTP route, the queue job or the Artisan command.
//! sentry-laravel sends them in several places (the transaction, the trace context, the
//! breadcrumbs and the tags). This module collects them in one shape for the issue page.
//!
//! The result is `None` when the event does not come from a Laravel app.

use serde_json::{Map, Value, json};

/// `{kind, route, queue_job, command, versions}`, or `None` for an event of another framework.
pub fn from(payload: &Map<String, Value>) -> Option<Value> {
    if !is_laravel(payload) {
        return None;
    }

    let empty = Map::new();
    let trace = object(path(payload, &["contexts", "trace"])).unwrap_or(&empty);
    let op = trace.get("op").and_then(Value::as_str).unwrap_or("");
    let trace_data = object(trace.get("data")).unwrap_or(&empty);
    let mut tags = object(payload.get("tags")).cloned().unwrap_or_default();
    let transaction = present(payload.get("transaction"));
    let job_crumb = last_breadcrumb(payload, |category| category == "queue.job");
    let command_crumb = last_breadcrumb(payload, |category| {
        category == "artisan.command" || category == "console.command"
    });

    let queue_job = (op == "queue.process" || job_crumb.is_some()).then(|| {
        let data = job_crumb.and_then(|crumb| object(crumb.get("data"))).unwrap_or(&empty);
        let attempts = present(data.get("attempts")).cloned().or_else(|| {
            trace_data
                .get("messaging.message.retry.count")
                .and_then(Value::as_i64)
                .map(|retries| json!(retries + 1))
        });

        filtered([
            ("job", first([data.get("resolved"), data.get("job"), transaction])),
            (
                "queue",
                first([data.get("queue"), trace_data.get("messaging.destination.name")]),
            ),
            (
                "connection",
                first([
                    data.get("connection"),
                    trace_data.get("messaging.destination.connection"),
                ]),
            ),
            ("attempts", attempts),
            ("message_id", first([trace_data.get("messaging.message.id")])),
        ])
    });

    // rollbar-php sends the command line in the server context.
    let argv = path(payload, &["contexts", "server", "argv"]).and_then(Value::as_array);
    let artisan_argv = argv.filter(|argv| {
        let script = argv.first().map(scalar_text).unwrap_or_default();
        argv.get(1).is_some_and(Value::is_string) && basename(&script) == "artisan"
    });

    if let Some(argv) = artisan_argv
        && command_crumb.is_none()
        && present(tags.get("command")).is_none()
    {
        tags.insert("command".to_owned(), argv[1].clone());
    }

    let command = (op.starts_with("console") || command_crumb.is_some() || present(tags.get("command")).is_some())
        .then(|| {
            let data = command_crumb
                .and_then(|crumb| object(crumb.get("data")))
                .unwrap_or(&empty);
            let name = present(tags.get("command")).cloned().or_else(|| {
                command_crumb
                    .and_then(|crumb| crumb.get("message"))
                    .and_then(Value::as_str)
                    .and_then(command_name)
                    .map(Value::String)
            });
            let input = present(data.get("input")).cloned().or_else(|| {
                artisan_argv.map(|argv| json!(argv[1..].iter().map(scalar_text).collect::<Vec<_>>().join(" ")))
            });

            filtered([
                ("name", name.or_else(|| transaction.cloned())),
                ("input", input),
                ("exit_code", first([data.get("exit"), data.get("exit_code")])),
                ("scheduled", op.contains("schedule").then_some(json!(true))),
            ])
        });

    let request = object(payload.get("request"));
    let route = (queue_job.is_none() && command.is_none() && (request.is_some() || op == "http.server")).then(|| {
        let request_field = |key: &str| request.and_then(|request| request.get(key));

        filtered([
            (
                "method",
                first([request_field("method"), trace_data.get("http.request.method")]),
            ),
            ("uri", first([trace_data.get("http.route"), transaction])),
            ("name", first([tags.get("route.name"), trace_data.get("route.name")])),
            (
                "action",
                first([trace_data.get("code.function"), tags.get("route.action")]),
            ),
            ("url", first([request_field("url")])),
        ])
    });

    let kind = if queue_job.is_some() {
        Some("queue_job")
    } else if command.is_some() {
        Some("command")
    } else if route.is_some() {
        Some("route")
    } else {
        None
    };
    let runtime = object(path(payload, &["contexts", "runtime"]));
    let php = runtime
        .filter(|runtime| runtime.get("name").and_then(Value::as_str) == Some("php"))
        .and_then(|runtime| text(runtime.get("version")));
    let sdk = [path(payload, &["sdk", "name"]), path(payload, &["sdk", "version"])]
        .map(|part| part.map(scalar_text).unwrap_or_default())
        .join(" ");

    Some(json!({
        "kind": kind,
        "route": non_empty(route),
        "queue_job": non_empty(queue_job),
        "command": non_empty(command),
        "versions": {
            "laravel": text(path(payload, &["modules", "laravel/framework"])).or_else(|| rollbar_laravel_version(payload)),
            "php": php,
            "sdk": Some(sdk.trim().to_owned()).filter(|sdk| !sdk.is_empty()),
        },
    }))
}

/// The Laravel version of a rollbar-laravel event: `framework` is `laravel 12.70.2`.
fn rollbar_laravel_version(payload: &Map<String, Value>) -> Option<String> {
    let framework = path(payload, &["contexts", "rollbar", "framework"])?.as_str()?.trim();
    let (name, version) = framework.split_once(char::is_whitespace)?;
    let version = version.trim();
    (name.eq_ignore_ascii_case("laravel") && !version.is_empty()).then(|| version.to_owned())
}

fn is_laravel(payload: &Map<String, Value>) -> bool {
    let contains_laravel = |value: Option<&Value>| {
        value
            .and_then(Value::as_str)
            .is_some_and(|text| text.to_lowercase().contains("laravel"))
    };

    contains_laravel(path(payload, &["sdk", "name"]))
        || present(path(payload, &["modules", "laravel/framework"])).is_some()
        || contains_laravel(path(payload, &["contexts", "rollbar", "framework"]))
}

/// The newest breadcrumb whose category matches.
fn last_breadcrumb(payload: &Map<String, Value>, matches: impl Fn(&str) -> bool) -> Option<&Map<String, Value>> {
    payload
        .get("breadcrumbs")
        .and_then(Value::as_array)?
        .iter()
        .rev()
        .filter_map(Value::as_object)
        .find(|crumb| crumb.get("category").and_then(Value::as_str).is_some_and(&matches))
}

/// The command name in a breadcrumb message such as `Starting Artisan command: export:nightly`.
fn command_name(message: &str) -> Option<String> {
    let first_line = message.split('\n').next().unwrap_or("");
    let lower = first_line.to_ascii_lowercase();
    let rest = match lower.rfind("artisan command:") {
        Some(start) => message[start + "artisan command:".len()..].trim_start(),
        None => message,
    };

    Some(rest.trim().to_owned()).filter(|name| !name.is_empty())
}

fn path<'a>(payload: &'a Map<String, Value>, keys: &[&str]) -> Option<&'a Value> {
    let (first, rest) = keys.split_first()?;

    rest.iter()
        .try_fold(payload.get(*first)?, |value, key| value.as_object()?.get(*key))
}

fn object(value: Option<&Value>) -> Option<&Map<String, Value>> {
    value.and_then(Value::as_object)
}

/// The value, unless it is missing or null (PHP `??`).
fn present(value: Option<&Value>) -> Option<&Value> {
    value.filter(|value| !value.is_null())
}

fn first<const N: usize>(values: [Option<&Value>; N]) -> Option<Value> {
    values.into_iter().find_map(present).cloned()
}

fn filtered<const N: usize>(fields: [(&str, Option<Value>); N]) -> Map<String, Value> {
    fields
        .into_iter()
        .filter_map(|(key, value)| value.map(|value| (key.to_owned(), value)))
        .collect()
}

fn non_empty(map: Option<Map<String, Value>>) -> Option<Map<String, Value>> {
    map.filter(|map| !map.is_empty())
}

/// A scalar as text, as PHP `strval` gives it. A list or an object is empty text.
fn scalar_text(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        Value::Number(number) => number.to_string(),
        Value::Bool(true) => "1".to_owned(),
        _ => String::new(),
    }
}

/// A scalar with text, or `None`.
fn text(value: Option<&Value>) -> Option<String> {
    let value = present(value)?;

    if value.is_array() || value.is_object() {
        return None;
    }

    Some(scalar_text(value)).filter(|text| !text.is_empty())
}

fn basename(path: &str) -> &str {
    path.rsplit(['/', '\\']).next().unwrap_or(path)
}
