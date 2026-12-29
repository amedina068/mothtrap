//! The Laravel facts of an event: the HTTP route, the queue job or the Artisan command, and the
//! versions. This module collects them in one shape for the issue page.
//!
//! The Mothtrap Laravel SDK (`mothtrap.php.laravel`) sends the facts in these contexts:
//!
//! - `framework`: the Laravel version. For a request, also the route name, the route URI and the action.
//! - `job`: the name, the id, the queue, the connection, the attempts and the max tries of a queue job.
//! - `command`: the name and the exit code of an Artisan command.
//! - `schedule`: the command, the description and the cron expression of a scheduled task that failed.
//! - `runtime`: the PHP version. The PHP SDK sends it.
//!
//! The stored events of v0.8.0 and older can come from sentry-laravel or rollbar-laravel. These SDKs
//! sent the facts in other places: the transaction, the trace context, the breadcrumbs, the tags and
//! `modules`. For each fact, the module reads the Mothtrap context first, then these places.
//!
//! The result is `None` when the event does not come from a Laravel app.

use serde_json::{Map, Value, json};

/// `{kind, route, queue_job, command, versions}`, or `None` for an event of another framework.
pub fn from(payload: &Map<String, Value>) -> Option<Value> {
    if !is_laravel(payload) {
        return None;
    }

    let empty = Map::new();
    let contexts = object(payload.get("contexts")).unwrap_or(&empty);
    let framework = laravel_framework(payload).unwrap_or(&empty);
    let job = object(contexts.get("job"));
    let command_context = object(contexts.get("command"));
    let schedule = object(contexts.get("schedule"));
    let job_field = |key: &str| job.and_then(|job| job.get(key));
    let command_field = |key: &str| command_context.and_then(|command| command.get(key));
    let schedule_field = |key: &str| schedule.and_then(|schedule| schedule.get(key));
    let trace = object(contexts.get("trace")).unwrap_or(&empty);
    let op = trace.get("op").and_then(Value::as_str).unwrap_or("");
    let trace_data = object(trace.get("data")).unwrap_or(&empty);
    let mut tags = object(payload.get("tags")).cloned().unwrap_or_default();
    let transaction = present(payload.get("transaction"));
    let job_crumb = last_breadcrumb(payload, |category| category == "queue.job");
    let command_crumb = last_breadcrumb(payload, |category| {
        category == "artisan.command" || category == "console.command"
    });

    let queue_job = (job.is_some() || op == "queue.process" || job_crumb.is_some()).then(|| {
        let data = job_crumb.and_then(|crumb| object(crumb.get("data"))).unwrap_or(&empty);
        let attempts = first([job_field("attempts"), data.get("attempts")]).or_else(|| {
            trace_data
                .get("messaging.message.retry.count")
                .and_then(Value::as_i64)
                .map(|retries| json!(retries.saturating_add(1)))
        });

        filtered([
            (
                "job",
                first([job_field("name"), data.get("resolved"), data.get("job"), transaction]),
            ),
            (
                "queue",
                first([
                    job_field("queue"),
                    data.get("queue"),
                    trace_data.get("messaging.destination.name"),
                ]),
            ),
            (
                "connection",
                first([
                    job_field("connection"),
                    data.get("connection"),
                    trace_data.get("messaging.destination.connection"),
                ]),
            ),
            ("attempts", attempts),
            ("max_tries", first([job_field("max_tries")])),
            (
                "message_id",
                first([job_field("id"), trace_data.get("messaging.message.id")]),
            ),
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

    let has_command = schedule.is_some()
        || command_context.is_some()
        || op.starts_with("console")
        || command_crumb.is_some()
        || present(tags.get("command")).is_some();
    let command = has_command.then(|| {
        let data = command_crumb
            .and_then(|crumb| object(crumb.get("data")))
            .unwrap_or(&empty);
        // A failed scheduled task runs inside `schedule:run`, so the task wins over the command.
        let name = first([
            schedule_field("command"),
            schedule_field("description"),
            command_field("name"),
            tags.get("command"),
        ])
        .or_else(|| {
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
            (
                "exit_code",
                first([command_field("exit_code"), data.get("exit"), data.get("exit_code")]),
            ),
            (
                "scheduled",
                (schedule.is_some() || op.contains("schedule")).then_some(json!(true)),
            ),
            ("expression", first([schedule_field("expression")])),
        ])
    });

    let request = object(payload.get("request"));
    // Laravel gives the route URI with no leading slash, for example `checkout/{order}`.
    let route_path = text(framework.get("route_uri")).map(|uri| json!(format!("/{}", uri.trim_start_matches('/'))));
    let has_route = request.is_some() || op == "http.server" || route_path.is_some();
    let route = (queue_job.is_none() && command.is_none() && has_route).then(|| {
        let request_field = |key: &str| request.and_then(|request| request.get(key));

        filtered([
            (
                "method",
                first([request_field("method"), trace_data.get("http.request.method")]),
            ),
            (
                "uri",
                route_path.or_else(|| first([trace_data.get("http.route"), transaction])),
            ),
            (
                "name",
                first([
                    framework.get("route_name"),
                    tags.get("route.name"),
                    trace_data.get("route.name"),
                ]),
            ),
            (
                "action",
                first([
                    framework.get("action"),
                    trace_data.get("code.function"),
                    tags.get("route.action"),
                ]),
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
    let runtime = object(contexts.get("runtime"));
    let php = runtime
        .filter(|runtime| runtime.get("name").and_then(Value::as_str) == Some("php"))
        .and_then(|runtime| text(runtime.get("version")));
    let sdk = [path(payload, &["sdk", "name"]), path(payload, &["sdk", "version"])]
        .map(|part| part.map(scalar_text).unwrap_or_default())
        .join(" ");
    let laravel = text(framework.get("version"))
        .or_else(|| text(path(payload, &["modules", "laravel/framework"])))
        .or_else(|| rollbar_laravel_version(payload));

    Some(json!({
        "kind": kind,
        "route": non_empty(route),
        "queue_job": non_empty(queue_job),
        "command": non_empty(command),
        "versions": {
            "laravel": laravel,
            "php": php,
            "sdk": Some(sdk.trim().to_owned()).filter(|sdk| !sdk.is_empty()),
        },
    }))
}

/// The `framework` context of the Mothtrap Laravel SDK, when its `name` is `laravel`.
fn laravel_framework(payload: &Map<String, Value>) -> Option<&Map<String, Value>> {
    object(path(payload, &["contexts", "framework"])).filter(|framework| contains_laravel(framework.get("name")))
}

/// The Laravel version of a rollbar-laravel event: `framework` is `laravel 12.70.2`.
fn rollbar_laravel_version(payload: &Map<String, Value>) -> Option<String> {
    let framework = path(payload, &["contexts", "rollbar", "framework"])?.as_str()?.trim();
    let (name, version) = framework.split_once(char::is_whitespace)?;
    let version = version.trim();
    (name.eq_ignore_ascii_case("laravel") && !version.is_empty()).then(|| version.to_owned())
}

fn is_laravel(payload: &Map<String, Value>) -> bool {
    contains_laravel(path(payload, &["sdk", "name"]))
        || laravel_framework(payload).is_some()
        || present(path(payload, &["modules", "laravel/framework"])).is_some()
        || contains_laravel(path(payload, &["contexts", "rollbar", "framework"]))
}

fn contains_laravel(value: Option<&Value>) -> bool {
    value
        .and_then(Value::as_str)
        .is_some_and(|text| text.to_lowercase().contains("laravel"))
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

#[cfg(test)]
mod tests {
    use super::*;

    fn laravel(payload: Value) -> Value {
        let Value::Object(payload) = payload else {
            panic!("The test payload must be an object.");
        };

        from(&payload).unwrap_or(Value::Null)
    }

    #[test]
    fn the_largest_retry_count_of_a_stored_event_stays() {
        let result = laravel(json!({
            "sdk": { "name": "sentry.php.laravel" },
            "contexts": { "trace": {
                "op": "queue.process",
                "data": { "messaging.message.retry.count": i64::MAX },
            } },
        }));

        assert_eq!(result["queue_job"]["attempts"], i64::MAX);
    }

    /// A mothtrap-laravel event: the SDK, the runtime, the OS and the framework contexts, and the
    /// fields and contexts of the test.
    fn mothtrap_event(fields: Value) -> Value {
        let mut event = json!({
            "sdk": { "name": "mothtrap.php.laravel", "version": "0.3.0" },
            "contexts": {
                "runtime": { "name": "php", "version": "8.4.28", "sapi": "cli" },
                "os": { "name": "Linux", "version": "6.8.0" },
                "framework": { "name": "laravel", "version": "13.17.0" },
            },
        });
        let Value::Object(fields) = fields else {
            panic!("The test fields must be an object.");
        };
        for (key, value) in fields {
            match (key.as_str(), value) {
                ("contexts", Value::Object(contexts)) => {
                    for (name, context) in contexts {
                        event["contexts"][name] = context;
                    }
                }
                (name, value) => event[name] = value,
            }
        }
        event
    }

    #[test]
    fn a_mothtrap_queue_job_reads_the_job_context() {
        let result = laravel(mothtrap_event(json!({
            "transaction": "App\\Jobs\\SendInvoiceEmail",
            "breadcrumbs": [
                { "category": "console.command", "message": "Starting queue:work" },
                { "category": "queue.job", "message": "Processing App\\Jobs\\SendInvoiceEmail" },
            ],
            "contexts": {
                "command": { "name": "queue:work" },
                "job": {
                    "name": "App\\Jobs\\SendInvoiceEmail",
                    "queue": "emails",
                    "connection": "redis",
                    "attempts": 3,
                    "id": "5d1c7b8e-2f4a-4e6b-9c3d-8a7f6e5d4c3b",
                    "max_tries": 3,
                },
            },
        })));

        assert_eq!(result["kind"], "queue_job");
        assert_eq!(
            result["queue_job"],
            json!({
                "job": "App\\Jobs\\SendInvoiceEmail",
                "queue": "emails",
                "connection": "redis",
                "attempts": 3,
                "max_tries": 3,
                "message_id": "5d1c7b8e-2f4a-4e6b-9c3d-8a7f6e5d4c3b",
            })
        );
        assert_eq!(result["command"], json!({ "name": "queue:work" }));
        assert_eq!(result["route"], Value::Null);
        assert_eq!(
            result["versions"],
            json!({ "laravel": "13.17.0", "php": "8.4.28", "sdk": "mothtrap.php.laravel 0.3.0" })
        );
    }

    #[test]
    fn a_mothtrap_request_reads_the_framework_context() {
        let result = laravel(mothtrap_event(json!({
            "transaction": "POST /checkout/{order}",
            "request": { "method": "POST", "url": "https://shop.example.com/checkout/77" },
            "contexts": {
                "framework": {
                    "name": "laravel",
                    "version": "13.2.0",
                    "route_name": "checkout.store",
                    "route_uri": "checkout/{order}",
                    "action": "App\\Http\\Controllers\\CheckoutController@store",
                },
            },
        })));

        assert_eq!(result["kind"], "route");
        assert_eq!(
            result["route"],
            json!({
                "method": "POST",
                "uri": "/checkout/{order}",
                "name": "checkout.store",
                "action": "App\\Http\\Controllers\\CheckoutController@store",
                "url": "https://shop.example.com/checkout/77",
            })
        );
        assert_eq!(result["versions"]["laravel"], "13.2.0");
    }

    #[test]
    fn a_mothtrap_command_reads_the_command_context() {
        let result = laravel(mothtrap_event(json!({
            "transaction": "export:nightly",
            "contexts": { "command": { "name": "export:nightly", "exit_code": 1 } },
        })));

        assert_eq!(result["kind"], "command");
        assert_eq!(result["command"], json!({ "name": "export:nightly", "exit_code": 1 }));
    }

    #[test]
    fn a_mothtrap_scheduled_task_reads_the_schedule_context() {
        let result = laravel(mothtrap_event(json!({
            "transaction": "'/usr/bin/php' 'artisan' reports:send",
            "contexts": {
                "command": { "name": "schedule:run" },
                "schedule": {
                    "command": "'/usr/bin/php' 'artisan' reports:send",
                    "description": null,
                    "expression": "0 * * * *",
                },
            },
        })));

        assert_eq!(result["kind"], "command");
        assert_eq!(
            result["command"],
            json!({
                "name": "'/usr/bin/php' 'artisan' reports:send",
                "scheduled": true,
                "expression": "0 * * * *",
            })
        );
    }

    #[test]
    fn the_framework_context_alone_marks_a_laravel_event() {
        let result = laravel(json!({
            "sdk": { "name": "custom.php" },
            "contexts": { "framework": { "name": "laravel", "version": "12.1.0" } },
        }));

        assert_eq!(result["kind"], Value::Null);
        assert_eq!(result["versions"]["laravel"], "12.1.0");
    }

    #[test]
    fn a_framework_context_of_another_framework_is_not_laravel() {
        let result = laravel(json!({
            "sdk": { "name": "mothtrap.python" },
            "contexts": { "framework": { "name": "django", "version": "5.1" } },
        }));

        assert_eq!(result, Value::Null);
    }

    #[test]
    fn a_stored_sentry_laravel_job_still_reads_the_old_places() {
        let result = laravel(json!({
            "sdk": { "name": "sentry.php.laravel", "version": "4.10.0" },
            "transaction": "App\\Jobs\\SendInvoiceEmail",
            "modules": { "laravel/framework": "v13.17.0" },
            "breadcrumbs": [{
                "category": "queue.job",
                "data": {
                    "resolved": "App\\Jobs\\SendInvoiceEmail",
                    "queue": "emails",
                    "connection": "redis",
                    "attempts": 3,
                },
            }],
            "contexts": {
                "runtime": { "name": "php", "version": "8.4.28" },
                "trace": {
                    "op": "queue.process",
                    "data": { "messaging.message.id": "5d1c7b8e-2f4a-4e6b-9c3d-8a7f6e5d4c3b" },
                },
            },
        }));

        assert_eq!(result["kind"], "queue_job");
        assert_eq!(
            result["queue_job"],
            json!({
                "job": "App\\Jobs\\SendInvoiceEmail",
                "queue": "emails",
                "connection": "redis",
                "attempts": 3,
                "message_id": "5d1c7b8e-2f4a-4e6b-9c3d-8a7f6e5d4c3b",
            })
        );
        assert_eq!(result["command"], Value::Null);
        assert_eq!(result["versions"]["laravel"], "v13.17.0");
        assert_eq!(result["versions"]["php"], "8.4.28");
    }

    #[test]
    fn a_stored_sentry_laravel_request_still_reads_the_trace() {
        let result = laravel(json!({
            "sdk": { "name": "sentry.php.laravel", "version": "4.10.0" },
            "transaction": "/checkout/{order}",
            "request": { "method": "POST", "url": "https://shop.example.com/checkout/77" },
            "tags": { "route.name": "checkout.store" },
            "contexts": {
                "trace": {
                    "op": "http.server",
                    "data": { "http.route": "/checkout/{order}", "code.function": "CheckoutController@store" },
                },
            },
        }));

        assert_eq!(result["kind"], "route");
        assert_eq!(
            result["route"],
            json!({
                "method": "POST",
                "uri": "/checkout/{order}",
                "name": "checkout.store",
                "action": "CheckoutController@store",
                "url": "https://shop.example.com/checkout/77",
            })
        );
    }
}
