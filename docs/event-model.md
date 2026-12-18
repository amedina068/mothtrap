# The normalized event model

This document is the contract for the event JSON in `events.payload`. The ingest writes it. The dashboard reads it. The model is a subset of the [Sentry event payload](https://develop.sentry.dev/sdk/data-model/event-payloads/), with the same field names. A Rollbar item and an event item of the ingest protocol v1 (`docs/ingest-v1.md`) become the same model.

These files belong to the contract:

| File | Content |
|---|---|
| `docs/event-model.md` | This document: the fields and the rules. |
| `docs/event-model.schema.json` | The JSON Schema (draft 2020-12) of the model. |
| `crates/ingest-core/src/model.rs` | The serde structs of the model. |
| `crates/ingest-core/src/limits.rs` | The size limits in Rust. |
| `src/support/event_payload.rs` | The gzip codec of the column. The worker writes with it, and the dashboard reads with it. |
| `tests/fixtures/events/*.json` | Normalized events. Each one matches the JSON Schema. |
| `tests/fixtures/raw/` | Raw SDK input and the normalized event that it must produce. |

`crates/ingest-core/tests/fixtures.rs` reads the fixtures. If the model and a fixture are different, the tests fail.

## The payload column

The worker serializes the event as UTF-8 JSON and compresses it with gzip. It writes the bytes into `events.payload`. It writes the size of the JSON before compression into `events.payload_size`.

- Rust uses `app::support::event_payload::encode` and `decode` (crate `flate2`). This is the only codec. `crates/ingest-core` has no codec.
- A payload always starts with the gzip bytes `1f 8b`. Any gzip level is valid.
- The PHP app of v0.2.0 used `App\Support\EventPayload::decode`. The Rust codec reads the payloads that it wrote.

## General rules

- The JSON never contains `null`. The worker omits a key that has no value. The free-form values (`extra`, `vars`, the `data` objects, the contexts) are the only exception.
- The model refuses unknown keys. The worker drops each input key that this document does not map.
- A time is RFC 3339 in UTC, with exactly 6 fraction digits and the letter `Z`: `2026-12-11T10:00:00.250000Z`.
- The worker converts a Unix time in seconds (a float) to a time. It rounds to the nearest microsecond. The float `1796983500.118` becomes `2026-12-11T10:05:00.118000Z`.
- The worker converts an RFC 3339 time with an offset to UTC. It rounds the fraction to 6 digits.
- `event_id` is a lowercase UUID with hyphens, 36 characters. It is the same value as `events.event_id`.
- A length limit counts characters, not bytes.
- No string and no object key contains the NUL character (`U+0000`). The worker removes it from the input before it reads the fields. A Postgres text column refuses NUL.
- The order of the keys in an object has no meaning.

## The fields

### Top level

| Field | Type | Required | Notes |
|---|---|---|---|
| `event_id` | string (UUID) | yes | Sentry sends 32 hex characters. The worker adds the hyphens. If the event has no id, the worker makes a random UUID v4. |
| `timestamp` | time | yes | The time from the SDK. If the SDK sent no time, the worker uses `received_at`. `events.occurred_at` gets this value. |
| `received_at` | time | yes | The time when the server accepted the event. `events.received_at` gets this value. |
| `platform` | string | yes | A Sentry platform name, for example `php`, `javascript`, `node`, `python`. If the SDK sent no platform, the value is `other`. |
| `level` | string | yes | `fatal`, `critical`, `error`, `warning`, `info`, or `debug`. See "Levels". |
| `logger` | string | no | The name of the logger. |
| `transaction` | string | no | The route, the job, or the task. Rollbar: `data.context`. |
| `server_name` | string | no | The host name. |
| `release` | string | no | The release version. |
| `dist` | string | no | The distribution of the release. |
| `environment` | string | no | For example `production`. |
| `message` | object | see note | The log message. The event has `message`, `exception`, or both. |
| `exception` | object | see note | `{"values": [...]}`, the chain of exceptions. |
| `stacktrace` | object | no | The stack trace of an event with no exception, for example a message with `attach_stacktrace`. |
| `raw_stacktrace` | object | no | The minified frames of `stacktrace`, when the worker applied a source map. See "Source maps". |
| `breadcrumbs` | array | no | The breadcrumbs, oldest first. |
| `user` | object | no | The user of the app that sent the event. |
| `request` | object | no | The HTTP request. |
| `contexts` | object | no | The contexts. |
| `tags` | object | no | A map of string to string. |
| `extra` | object | no | Free-form data. |
| `fingerprint` | array of strings | no | The grouping fingerprint from the SDK. `{{ default }}` keeps its meaning. |
| `sdk` | object | no | The SDK or notifier that sent the event. |
| `modules` | object | no | A map of package name to version. |
| `debug_meta` | object | no | `{"images": [...]}`: the debug ids of the minified files. Each image has `type` (`sourcemap`), `code_file` (the URL of the file) and `debug_id` (a lowercase UUID). At most 100 images. The Sentry JavaScript SDKs send it. |
| `source` | object | yes | The protocol and the route: `{"protocol": "sentry", "endpoint": "envelope" or "store"}`, `{"protocol": "rollbar", "endpoint": "item"}`, or `{"protocol": "rustybar", "endpoint": "batch"}` for the protocol v1. The value `rustybar` keeps the name of protocol 1.0, because the stored events have it. |

If an event has no message and no exception after normalization, the worker sets `message.formatted` to `<unlabeled event>`.

### `message`

| Field | Type | Notes |
|---|---|---|
| `formatted` | string | Required. The text that the dashboard shows. |
| `message` | string | The template before the SDK applied the parameters, for example `Retrying charge %s of %s`. |
| `params` | array | The parameters of the template. |

A Sentry `message` can be a string. The worker makes it `{"formatted": "<string>"}`. A Sentry `logentry` object has the same fields. If the event has `logentry` and `message`, `logentry` wins. If `formatted` is missing, the worker copies `message` into it.

### `exception.values[]`

The values are in chain order: the oldest exception first, the exception that the app raised last at the end. This is the Sentry order. The issue title comes from the last value.

| Field | Type | Notes |
|---|---|---|
| `type` | string | The class of the exception. |
| `value` | string | The message of the exception. |
| `module` | string | The module or the namespace of the class. |
| `mechanism` | object | How the SDK captured the exception. |
| `stacktrace` | object | `{"frames": [...]}`. |
| `raw_stacktrace` | object | The minified frames of `stacktrace`, when the worker applied a source map. See "Source maps". |

Each value has `type`, `value`, or both. The worker drops a value with neither.

`mechanism` has these fields: `type` (required), `handled`, `synthetic`, `description`, `source`, `exception_id`, `parent_id`, and `data`. The worker drops the other mechanism keys.

### `stacktrace.frames[]`

The frames are oldest first. The last frame is the frame that raised the exception. Sentry SDKs and Rollbar SDKs both send this order. The worker does not reverse the frames.

| Field | Type | Notes |
|---|---|---|
| `filename` | string | The path relative to the app, or the URL of the script. |
| `abs_path` | string | The absolute path or the full URL. |
| `module` | string | The module, for example `shop.refunds`. |
| `function` | string | The function or the method, for example `App\Jobs\SendInvoiceEmail::handle`. |
| `lineno` | integer | The line number. |
| `colno` | integer | The column number. |
| `in_app` | boolean | Required. True when the frame is code of the app. See "In-app frames". |
| `pre_context` | array of strings | The source lines before `context_line`. |
| `context_line` | string | The source line of the frame. |
| `post_context` | array of strings | The source lines after `context_line`. |
| `vars` | object | The local variables. |

The worker drops the other frame keys, for example `raw_function`, `platform`, and `instruction_addr`.

The Sentry input keeps the images of `debug_meta.images` with `type = sourcemap` in `debug_meta`. It drops the other images.

### `breadcrumbs[]`

The breadcrumbs are oldest first.

| Field | Type | Notes |
|---|---|---|
| `timestamp` | time | Required. If the SDK sent no time, the worker uses the event `timestamp`. |
| `type` | string | Required. If the SDK sent no type, the value is `default`. |
| `category` | string | For example `navigation`, `console`, `http`, `queue.job`. |
| `message` | string | |
| `level` | string | Required. If the SDK sent no level, the value is `info`. See "Levels". |
| `data` | object | Free-form data. |

Sentry sends the breadcrumbs as an array, or as `{"values": [...]}`. The model always has an array.

### `user`

| Field | Type | Notes |
|---|---|---|
| `id` | string | A number id becomes a string. `events.user_id` gets this value. |
| `email` | string | |
| `username` | string | |
| `name` | string | |
| `ip_address` | string | The value `{{auto}}` (Sentry) becomes the IP address of the HTTP client. |
| `data` | object | The other keys that the SDK sent for the user. |

### `request`

| Field | Type | Notes |
|---|---|---|
| `method` | string | Uppercase, for example `POST`. |
| `url` | string | The URL with no query string and no fragment. |
| `query_string` | string | The query string with no leading `?`. |
| `headers` | object | A map of string to string. |
| `cookies` | object | A map of string to string. |
| `env` | object | A map of string to string, for example `REMOTE_ADDR`. |
| `data` | object, array, or string | The request body. |

The worker applies these rules to a Sentry request:

- If `url` has a query string and `query_string` is missing, the worker moves the query string out of `url`.
- If `url` has a query string and `query_string` is set, the worker removes the query string from `url` and keeps `query_string`.
- A `query_string` object or list of pairs becomes `key=value` pairs joined with `&`, in the order of the input. The worker percent-encodes them as a form.
- A header value that is an array becomes one string, joined with `, `. sentry-php sends the headers in this form.
- A list of `[name, value]` pairs becomes a map. The worker joins two values of the same name with `, `.
- A `cookies` string (`a=1; b=2`) becomes a map.
- The worker keeps the header names as the SDK sent them.

### `contexts`

`contexts` is an object of objects. The model has typed fields for 5 contexts. Each typed context also keeps the other keys that the SDK sent.

| Context | Typed fields |
|---|---|
| `os` | `name`, `version`, `build`, `kernel_version` |
| `runtime` | `name`, `version` |
| `browser` | `name`, `version` |
| `device` | `name`, `family`, `model`, `brand`, `arch`, `simulator` |
| `trace` | `trace_id` (32 hex), `span_id` (16 hex), `parent_span_id` (16 hex), `op`, `status`, `data` |

Each other key is a free context, for example `app`, `client`, `server`, or a context that the app sets. A sentry-laravel queue job sends `trace` with `op` `queue.process` and the job data in `trace.data`. It also sends a `queue.job` breadcrumb with the job name, the queue, the connection, and the attempts.

The worker drops a context that is not an object. The worker writes `trace_id`, `span_id`, and `parent_span_id` in lowercase. It drops an id that is not hex of the correct length.

The worker does not parse the `User-Agent` header. `contexts.browser` exists only when the SDK sends it.

### `tags`

A Sentry tag list (`[["key", "value"], ...]`) becomes a map. A value that is not a string becomes a string. If a key has more than 64 characters, the worker drops the tag.

### `sdk`

| Field | Type | Notes |
|---|---|---|
| `name` | string | Required. For example `sentry.php.laravel` or `rollbar-browser-js`. |
| `version` | string | |
| `integrations` | array of strings | |
| `packages` | array of `{name, version}` | |

## Levels

The worker maps the level of the event and of each breadcrumb with this table.

| Input | Model |
|---|---|
| `fatal` | `fatal` |
| `critical` | `critical` (Rollbar only) |
| `error` | `error` |
| `warning`, `warn` | `warning` |
| `info`, `log` | `info` |
| `debug` | `debug` |

The comparison ignores case. If an event has no level or an unknown level, the level is `error`. The Rollbar `message` body is different: its default level is `info`. If a breadcrumb has no level or an unknown level, the level is `info`.

## The Sentry input

The worker reads the `event` items of an envelope and the body of `/store/`. Both have the same event JSON. These rules apply in addition to the field notes:

- `event_id` comes from the event JSON. If it is missing, it comes from the envelope header. sentry-php puts it only in the envelope header.
- The legacy keys `sentry.interfaces.Message`, `sentry.interfaces.Exception`, `sentry.interfaces.Stacktrace`, `sentry.interfaces.Http`, and `sentry.interfaces.User` map to `message`, `exception`, `stacktrace`, `request`, and `user`. The worker reads a legacy key only when the short key is missing.
- `exception` can be an array of values. The model always has `{"values": [...]}`.
- A key with the value `null` is a missing key.
- The worker drops the other top-level keys, for example `threads`, `debug_meta`, `spans`, and `start_timestamp`.

## The Rollbar input

A Rollbar item is `{"access_token": "...", "data": {...}}`. The worker never stores `access_token`. This table maps each key of `data`.

| Rollbar | Model | Rule |
|---|---|---|
| `uuid` | `event_id` | Lowercase. If the item has no `uuid`, the worker makes a random UUID v4. |
| `timestamp` (seconds) | `timestamp` | If it is missing, the worker uses `received_at`. |
| `level` | `level` | See "Levels". If it is missing, the level is `error`, except for a `message` body (`info`). |
| `environment` | `environment` | |
| `language` | `platform`, `contexts.runtime` | See "Rollbar language". |
| `platform` | `contexts.rollbar.platform` | For example `browser` or `linux`. |
| `framework` | `contexts.rollbar.framework` | |
| `context` | `transaction` | |
| `code_version` | `release` | If it is missing, the worker uses `server.code_version`, then `client.javascript.code_version`. |
| `body.trace` | `exception.values[0]` | See "Rollbar traces". |
| `body.trace_chain` | `exception.values` | Rollbar sends the newest exception first. The worker reverses the list to oldest first. |
| `body.message.body` | `message.formatted` | The other keys of `body.message` go into `extra`. |
| `body.crash_report.raw` | `exception.values[0]`, `extra.crash_report` | `type` is `CrashReport`. `value` is the first line of `raw`. `extra.crash_report` keeps the full text. |
| `body.telemetry` | `breadcrumbs` | See "Rollbar telemetry". |
| `person.id` | `user.id` | A number becomes a string. |
| `person.username` | `user.username` | |
| `person.email` | `user.email` | |
| `request.url` | `request.url` | The query string moves to `request.query_string`. |
| `request.method` | `request.method` | Uppercase. |
| `request.headers` | `request.headers` | |
| `request.query_string` | `request.query_string` | The worker removes a leading `?`. |
| `request.GET` | `request.query_string` | Only when `query_string` and the query of `url` are missing. |
| `request.POST` | `request.data` | When it is not empty. |
| `request.body` | `request.data` | When `POST` is missing or empty. |
| `request.user_ip` | `user.ip_address` | The value `$remote_ip` becomes the IP address of the HTTP client. |
| `server.host` | `server_name` | |
| `server` (other keys) | `contexts.server` | For example `root`, `branch`, `pid`, `argv`. |
| `client` | `contexts.client` | The worker copies the full object. |
| `client.javascript.browser` | `request.headers.User-Agent` | Only when the request has no `User-Agent` header. |
| `custom` | `extra` | |
| `fingerprint` (string) | `fingerprint` | The string becomes an array with one value. |
| `title` | `contexts.rollbar.title` | The issue title of the item. |
| `notifier.name`, `notifier.version` | `sdk.name`, `sdk.version` | |

The worker drops the other keys, for example `endpoint`, `attributes`, `notifier.diagnostic`, `request.params`, and `request.files_keys`.

### Rollbar traces

| Rollbar | Model |
|---|---|
| `exception.class` | `type` |
| `exception.message` | `value` |
| `exception.description` | `mechanism` = `{"type": "rollbar", "description": ...}` |
| `frames[].filename` | `abs_path`, and `filename` relative to `server.root` |
| `frames[].lineno`, `frames[].colno` | `lineno`, `colno` |
| `frames[].method` | `function` |
| `frames[].class_name` | `module` |
| `frames[].code` | `context_line` |
| `frames[].context.pre`, `frames[].context.post` | `pre_context`, `post_context` |
| `frames[].locals` | `vars` |

A Rollbar frame has no `in_app`. The worker applies "In-app frames" to `abs_path`. The worker drops `argspec`, `varargspec`, `keywordspec`, and `args`.

`filename` is the path relative to the project folder of the app. When `server.root` is set and `frames[].filename` starts with it, the worker removes `server.root` and the next `/`. Another path stays as it is. `abs_path` keeps the path that the SDK sent. The Sentry input has no root field: sentry-php sends `filename` relative to the project folder itself.

rollbar-php (and rollbar-laravel, which sends with rollbar-php) names each frame with the function that the line calls, as a PHP backtrace does. The frame of the throw has no `method`. After the grouping, the worker moves each name to the next newer frame, as the Sentry PHP SDK does. Then each frame has the function that holds its line, and the oldest frame has no function. The worker does this only when `notifier.name` is `rollbar-php`.

The grouping reads the names before the move, so a rollbar-php event gets the fingerprint of v0.3.1, and it joins the issue of v0.3.1. The culprit and the stored event use the moved names. The culprit of an issue of v0.3.1 does not change, because the worker writes the culprit only on a new issue.

### PHP 8.4 closure names

PHP 8.4 and later put the place of a closure into its name. The Rollbar input and the Sentry input both carry these names. Examples:

- `Illuminate\Pipeline\Pipeline::{closure:Illuminate\Pipeline\Pipeline::carry():194}`, a closure in a method.
- `{closure:{closure:/srv/app/routes/web.php:13}:21}`, a closure in a closure in a file.

PHP 8.3 and older name each of these `{closure}`. A line number or a deploy folder in the name changes with a vendor upgrade or a new release folder.

The fingerprint and the secondary hash read each `{closure:…}` as `{closure}`. A nested name is one `{closure}`. A name that the ingest cut, with no closing brace, is `{closure}` to its end. So PHP 8.3 and PHP 8.4 names give the same fingerprint. The stored event keeps the names that the SDK sent.

The culprit keeps the closure name, but a file path in it becomes relative to the project folder, for example `{closure:{closure:routes/web.php:13}:21}`. The project folder is the part of `abs_path` before the relative `filename` of a frame. If no frame gives the folder, or the path is outside it, the culprit shows the basename of the path. `abs_path` keeps the full path.

v0.3.3 and older hashed the names as they came. An issue of a PHP 8.4 app has the old fingerprint until its next event. For each event with a `{closure:` name, the worker also computes the hashes of v0.3.3. The worker finds the issue in this order:

1. The issue with the new fingerprint.
2. The issue with the fingerprint of v0.3.3. The worker writes the new fingerprint on this issue. If the issue has the secondary hash of v0.3.3, the worker also writes the new secondary hash.
3. The issue with the new secondary hash.

Step 2 runs in the write transaction of the batch, which holds the write lock. Step 2 runs only when step 1 found no issue, so the unique key on `(project_id, fingerprint)` holds. If two issues exist, one with each fingerprint, the event joins the issue with the new fingerprint, and the old issue does not change.

The fallback finds only an event with the same frames as the issue of v0.3.3. If the first event after the upgrade has a new vendor line, v0.3.3 also made a new issue for it. The fallback needs no data migration. Remove step 2 and `Grouping::legacy` in v0.5. By then, each active issue of a PHP 8.4 app has its new fingerprint.

### Migration bridge

An app that moves from rollbar-php (or rollbar-laravel) to a Mothtrap SDK sends the same error with two naming forms of the frames. rollbar-php names each frame with the function that its line calls. The Mothtrap SDKs name each frame with the function that holds its line. The fingerprint reads these names, so the two SDKs give two fingerprints for one error. `docs/ingest-v1.md`, section 14, gives the protocol rule.

For each PHP event (`platform` = `php`) from rollbar-php or from the v1 route, `Grouping::bridge` has the fingerprint and the secondary hash of the other naming form:

- For a v1 event, each function name moves one frame toward the older end. The newest frame gets no function. This is the form of rollbar-php.
- For a rollbar-php event, each function name moves one frame toward the newer end. The oldest frame gets no function. This is the form of the v1 route and of sentry-php.
- For a v1 message event with no exception, the bridge fingerprint is the hash of `message.formatted`. rollbar-php hashes the formatted text. The fingerprint of the v1 event reads the template first.

An event with a custom `fingerprint` gets no bridge. The SDK sends the same strings in both forms. A JavaScript event gets no bridge, because rollbar.js and the browser SDK name the frames in the same form. A sentry-php event gets no bridge, because sentry-php names the frames as the Mothtrap SDKs do.

The worker finds the issue in this order:

1. The issue with the fingerprint of the event.
2. The issue with the fingerprint of v0.3.3, when the event has a PHP 8.4 closure name ("PHP 8.4 closure names").
3. The issue with the bridge fingerprint. For a v1 event, the worker writes the fingerprint and the secondary hash of the event on this issue. An issue that a rollbar-php event finds keeps its fingerprint.
4. The issue with the secondary hash of the event, then the issue with the bridge secondary hash.

Steps 2 and 3 run in the write transaction of the batch, which holds the write lock. They run only when step 1 found no issue, so the unique key on `(project_id, fingerprint)` holds. The lookups read the unique index of `(project_id, fingerprint)` and the index of `(project_id, secondary_hash)`.

The effects:

- The first v1 event of an error joins the issue of rollbar-php. The issue gets the v1 fingerprint.
- A rollbar-php event of the same error after that point finds the issue by the bridge in the other direction. Examples are an old server in a rolling deploy and a queue worker that did not restart.
- `issues.fingerprint` changes only on an issue that a v1 event joined. No data migration runs. The culprit and the title of the issue do not change.

The bridge has these limits:

- The move of the names is correct only when the oldest frame of each trace has no function. A PHP trace starts at the `{main}` script, which has no function. If the worker cut the frames of a long trace, the bridge hash can differ.
- A rollbar-php message event cannot compute the template hash. After a v1 message event joins the issue, a rollbar-php event of the same message makes a new issue.
- The bridge reads the closure names as `{closure}`. It does not find an issue of v0.3.3 with the PHP 8.4 closure names of rollbar-php.

v1.0.0 removes the Rollbar route and the direction "rollbar-php to v1". The direction "v1 to rollbar-php" stays one more minor version. Then the bridge and the closure fallback go together.

### Rollbar language

`language` can have a version, for example `python 3.13.1`. rollbar-php 4.2.1 sends only `php`, with no version. The worker reads the first word as the name, in lowercase. If the value has a second word, the worker writes `contexts.runtime` = `{"name": <name>, "version": <second word>}`.

| Name | `platform` |
|---|---|
| `javascript` | `javascript` if `data.client` is set or `data.platform` is `browser`. Else `node`. |
| `python`, `php`, `ruby`, `java`, `go` | The same name. |
| Other or missing | `other` |

### Rollbar telemetry

`timestamp_ms` becomes `timestamp`. `level` maps with "Levels". `data` is `body` without the keys that the table moves. If no key stays, the breadcrumb has no `data`.

| `type` | `type` | `category` | `message` |
|---|---|---|---|
| `log` | `default` | `console` | `body.message` |
| `network` | `http` | `body.subtype` (`xhr` or `fetch`) | none |
| `dom` | `default` | `ui.` + `body.subtype`, for example `ui.click` | `body.element` |
| `navigation` | `navigation` | `navigation` | none |
| `error` | `error` | `error` | `body.message` |
| `manual` | `default` | `manual` | `body.message` |
| other | `default` | the Rollbar `type` | none |

## The protocol v1 input

The route `POST /api/ingest/v1/batch` receives a batch of the ingest protocol v1. The worker reads the `data` object of each `event` item. `docs/ingest-v1.md`, section 13, gives the full map. `source` is `{"protocol": "rustybar", "endpoint": "batch"}`.

These rules apply now:

- `event_id` is the `id` of the item, in lowercase. If the item has no `id`, the HTTP handler makes a random UUID v4.
- `timestamp`, `level`, `platform`, `logger`, `transaction`, `server_name`, `release`, `dist`, `environment`, `tags`, `extra`, `fingerprint` and `modules` have the same names and the same limits as in the Sentry input.
- `message.formatted` maps to `message.formatted`. `message.template` maps to `message.message`. `message.params` maps to `message.params`.
- The SDK sends `exceptions` and each list of `frames` newest first. The worker reverses each list to oldest first, and keeps the newest 10 exceptions.
- `exceptions[].message` maps to `exception.values[].value`. `mechanism` keeps `type`, `handled`, `synthetic` and `data`.
- `frames[].file`, `line`, `column` and `context.pre`, `context.line`, `context.post` map to `filename`, `lineno`, `colno`, `pre_context`, `context_line` and `post_context`.
- The `sdk` object of the batch goes into each event. If the batch has no `sdk`, the event gets `{"name": "unknown"}`.
- `breadcrumbs` keep their order (oldest first) and the newest 100. A breadcrumb with no `type` gets `default`. A breadcrumb with no `level` gets `info`.
- `user.id` is always a string. When `user.infer_ip` is true and `user.ip_address` is missing, `ip_address` is the client address of the HTTP request. The model does not keep `infer_ip`. Other keys of `user` are dropped. `user.data` keeps the free-form data.
- `request.body` maps to `request.data`. `request.query` maps to `request.query_string`. An object gives form-encoded `key=value` pairs joined with `&`, and a list value gives one pair for each value (`items=12&items=15`). A string loses one leading `?`. A query string in `request.url` moves to `query_string` when `query` is missing.
- `contexts.os`, `runtime`, `browser` and `device` get their typed fields. Each other context that is an object is a free context. The server drops the `mothtrap`, the `rustybar` and the `trace` contexts of the SDK. The top-level `trace` object becomes `contexts.trace`, with only `trace_id`, `span_id` and `parent_span_id`.
- `contexts.mothtrap` holds the facts of the server: `clock_skew_seconds` and `request_body_omitted` (the `request.body_omitted` of the SDK). The events that the server stored before v0.5.0 have these facts in `contexts.rustybar`. The dashboard, the API and the MCP servers show each context as it is stored, so both names show.
- The clock correction: when `sent_at` of the batch and `received_at` differ by more than 60 seconds, the worker moves `timestamp` and each breadcrumb `timestamp` by the difference. `clock_skew_seconds` is an integer: `received_at` minus `sent_at`, in whole seconds, with the fraction dropped. A positive value means that the clock of the client is behind. If a moved time is outside the years 0001 to 9999, the event gets `received_at`.
- The module rule of JavaScript frames: in an event with `platform = javascript`, a frame with no `module` gets the path of its `abs_path` (else `filename`) with no origin, no query and no content hash. The content hash follows a `-` or a `.` at the end of the file name. It is 8 to 32 lowercase hex characters with a digit (webpack), or 8 characters of `A-Za-z0-9_-` with a digit or an uppercase letter (Rollup, Vite, esbuild). `https://shop.example.com/build/assets/app-3f9c2a1b.js` becomes `build/assets/app.js`.
- The normalizer drops each field that the protocol does not define.

## Source maps

A CI job uploads the source maps of a release through `/api/v1` (`ARCHITECTURE.md`, "Source maps"). The worker applies them after the normalization and before the PII scrubber and the grouping.

- A frame gets a lookup when its `abs_path`, else its `filename`, with no query and no fragment, ends with `.js`, `.mjs`, `.cjs` or `.jsx`.
- The map of a frame: first the map with the debug id of the `debug_meta` image whose `code_file` is the URL of the frame. Then the map of the release of the event whose `source_file` is the full URL, then `~/` and the path of the URL.
- The worker looks up the token at `lineno - 1` and `colno - 1`. A token on another line, or with no source, gives no change.
- A frame with a token gets the original `lineno` and `colno`. `filename` and `module` get the source path of the map with no `webpack://<name>/`, `webpack:///`, `vite://`, `./` or leading `../`. `abs_path` keeps the URL of the bundle. A path with a `node_modules` folder sets `in_app` to false.
- `function` gets the name of the token at the call site of the caller frame (the frame before it). With no such name, the minified name stays.
- `pre_context`, `context_line` and `post_context` come from `sourcesContent`: 5 lines on each side.
- A frame of the bundle with no token gets the module rule of JavaScript frames (see "The protocol v1 input"), so the grouping does not change with the content hash.
- A stack trace with at least one changed frame keeps its minified frames in `raw_stacktrace`. A raw frame has only `filename`, `abs_path`, `module`, `function`, `lineno`, `colno` and `in_app`.
- With no map, the frames do not change, and the event has no `raw_stacktrace`.

The grouping reads the changed frames. An issue of minified events from before the upload does not join the issue of the new events.

## In-app frames

If a frame has `in_app`, the worker keeps the value. If a frame has no `in_app`, the worker sets it with this rule. A frame is not in-app when its `abs_path`, or else its `filename`, matches one of these conditions:

- The path contains `/vendor/`, `/node_modules/`, `/site-packages/`, or `/dist-packages/`.
- The path starts with `/usr/lib/` or `/usr/local/lib/`.
- The path starts with `<` (for example `<frozen importlib>`) or with `node:`.

All other frames are in-app.

## PII rules

The scrubber runs after the normalization and before the worker writes the event. When `projects.scrub_defaults` is true, the scrubber applies the default rules. The scrubber puts the string `[Filtered]` in place of each value that it removes. The key stays.

1. **Headers.** The values of `Authorization`, `Proxy-Authorization`, `Cookie`, and `Set-Cookie` become `[Filtered]`. The comparison ignores case.
2. **Cookies.** Every value of `request.cookies` becomes `[Filtered]`.
3. **Sensitive keys.** Before the match, the scrubber changes the key to lowercase and puts `_` in place of each `-` and each space. So `X-Api-Key`, `access-key`, and `Client Secret` match. A key matches in one of three ways:
   - The form contains one of these words: `password`, `passwd`, `pwd`, `secret`, `token`, `api_key`, `apikey`, `access_key`, `auth`, `credentials`, `cookie`, `session`, `csrf`, `xsrf`, `private_key`, `client_secret`, `credit_card`, `card_number`, `cvv`, `ssn`, `signature`, `jwt`, `bearer`, `sessid`, `dsn`. So `PHPSESSID` and `SENTRY_DSN` match.
   - One part of the form is `sig`, `otp`, `pin`, or `sid`. The parts are split at `_`, `.`, `[`, and `]`. So `otp_code` and `user[pin]` match, and `footprint` and `design` do not.
   - The full form, or its last part after `.`, `[`, or `]`, is `code` or `key`. So `code`, `user[code]`, and `redis.key` match, and `status_code`, `exit_code`, and `code.function` do not.

   The full value of a matching key becomes `[Filtered]`, also when it is an object, an array, or a number.
4. **Card numbers.** In a string, a run of 13 to 19 digits that passes the Luhn check becomes `[Filtered]`. One space or one hyphen between two digits is part of the run.
5. **Secrets in text.** In a string, these values become `[Filtered]`, in this order:
   - The password in the user info of a URL: `postgres://app:hunter2@db/app` becomes `postgres://app:[Filtered]@db/app`.
   - A Mothtrap key: `mts_`, `mtp_`, `rbs_` or `rbp_` and 32 hex characters.
   - A JSON Web Token: `eyJ…`, a dot, `eyJ…`, a dot, and the signature.
   - A token after `Bearer` with 8 or more characters and at least one digit or symbol. `Bearer authentication` stays.
   - A bcrypt hash (`$2y$10$…`) and an Argon2 hash (`$argon2id$…`).
   - The value of a sensitive key (rule 3) in `key=value`, `key = 'value'`, `"key": "value"`, and `'key': 'value'`. Only the value changes: `password=x` becomes `password=[Filtered]`. A key with no quotes, a colon, and a quoted value is prose, so `code: 'E1'` stays.
   - An email address.
6. **URLs.** In `request.url`, `breadcrumbs[].data.url`, and the `Referer` and `Origin` headers, the password of the user info becomes `[Filtered]`. A path part becomes `[Filtered]` when it looks like a token: 32 or more characters of `A-Z`, `a-z`, `0-9`, `_`, and `-`, at least one digit, three or fewer `_` and `-`, and not a UUID. Rules 4 and 5 apply to the other path parts. For example, `https://shop.example.com/reset/a1b2c3d4e5f6a7b8c9d0e1f2a3b4c5d6e7f8` becomes `https://shop.example.com/reset/[Filtered]`.

Rules 3, 5, and 6 are the same as the rules of the scrubber of the Mothtrap SDKs (`Scrubber.php` of `mothtrap-php`), so the SDKs and the server filter the same values. The server applies them to the events of all protocols: Sentry, Rollbar, and Mothtrap v1.

The scrubber applies rule 3 to the keys in these places, at all depths: `request.headers`, `request.data`, `request.env`, the parameters of `request.query_string`, the query parameters of `request.url`, `extra`, `contexts`, frame `vars`, breadcrumb `data`, `user.data`, `mechanism.data`, and the objects in `message.params`.

Some fields of the known contexts are not strings: `contexts.device.simulator` (a boolean) and `contexts.trace.data` (an object). These fields cannot hold `[Filtered]`. When the key of one of these fields matches rule 3 or a project word, the scrubber removes the field. In `request.query_string` and in `request.url`, the value becomes `key=[Filtered]` with no percent-encoding. A percent-encoded value that has a secret of rule 5 after the decode also becomes `[Filtered]`, for example `email=ana%40example.com`. The fragment of `request.url` stays.

Breadcrumbs also carry URLs. The fetch and xhr breadcrumbs of the browser SDKs and the http breadcrumbs of the server SDKs keep the query string in `data.url`. The scrubber applies the rules of `request.url` to `breadcrumbs[].data.url`. It applies the rules of `request.query_string` to `breadcrumbs[].data["http.query"]`. For example, `https://api.example.com/me?access_token=abc&page=2` becomes `https://api.example.com/me?access_token=[Filtered]&page=2`.

When `request.data` is a string, the scrubber reads it first:

- A JSON object or array: the scrubber applies rules 3, 5, and 4 to the parsed value. Then it writes the value back as a string.
- Text that starts with `{` or `[` but is not valid JSON, for example a body that the SDK cut: each `"key": value` with a sensitive key becomes `"key": "[Filtered]"`. The value can be a string, an object, an array, or a scalar. Then rules 5 and 4 apply.
- A form body: the request has `Content-Type: application/x-www-form-urlencoded`, or the string is `key=value` pairs joined by `&`. The scrubber applies the rules of `request.query_string`. For example, `email=ana%40example.com&password=x&page=2` becomes `email=[Filtered]&password=[Filtered]&page=2`.
- Other text: rules 5 and 4 apply.

The normalization keeps the full string of `request.data`, so that the scrubber reads the full body. After the scrubber, the string is cut to 1,024 characters, also when the project has no PII rules.

The scrubber applies rules 5 and 4 to the strings in the same places, and to `message.formatted`, `message.message`, the strings in `message.params`, `exception.values[].value`, `exception.values[].mechanism.description`, and `breadcrumbs[].message`. So an email in an exception message becomes `[Filtered]`. Rules 4 and 5 do not apply to numbers.

The key rules apply only in the places of the list above. The scrubber does not read the other fields of an exception, a frame, or a breadcrumb, for example `mechanism.type` and `mechanism.handled`, the file names, the function names, and the source lines. The dashboard reads `data.method`, `data.url`, `data.status_code`, `data.from`, and `data.to` of a breadcrumb, and `code.function` of `contexts.trace.data`. No key rule matches these keys. A key such as `redis.key` or `code` in breadcrumb `data` becomes `[Filtered]`. This is the rule of the SDKs.

The scrubber fails closed. If the scrubbed event does not match the model, the worker drops the event. The worker never stores the event without the PII rules.

The default rules do not change `tags`, `transaction`, or the fields of `user` other than `user.data`. This is a decision: the grouping, the search, the issue filters, and `users_seen` need these values. The Mothtrap SDKs scrub the tags and the transaction before they send the event. The protocol (`docs/ingest-v1.md`) does not tell the server to scrub them, so the server keeps them for all protocols. A tag key such as `session` keeps its value. If an app puts a secret in a tag or in the transaction name, the app must remove it before it sends the event. The PII rules of the project (`projects.scrub_rules`) add to the default rules. The scrubber compares the project words with the same normal form of the key.

`tests/fixtures/events/pii-scrubbed.json` shows each rule.

## Size limits

`ingest_core::limits` and the JSON Schema have the same numbers. A test compares them.

| Item | Limit | When the input is larger |
|---|---|---|
| The event JSON | 1 MiB (1,048,576 bytes) | See "Event too large". |
| `exception.values` | 10 values | The worker keeps the newest 10 (the last 10). |
| `stacktrace.frames` | 250 frames | The worker keeps the oldest 50 and the newest 200. |
| `breadcrumbs` | 100 | The worker keeps the newest 100. |
| `pre_context`, `post_context` | 5 lines each | The worker keeps the 5 lines nearest to `context_line`. |
| A source line | 1,024 characters | Cut. |
| `message.formatted`, `message.message`, `exception.values[].value` | 8,192 characters | Cut. |
| A tag key | 64 characters | The worker drops the tag. |
| A tag value | 200 characters | Cut. |
| `release` | 200 characters | Cut. |
| `environment` | 64 characters | Cut. |
| `transaction` | 200 characters | Cut. |
| `platform` | 32 characters | Cut. |
| `user.id` | 128 characters | Cut. |
| The depth of a free-form value | 5 levels | A deeper value becomes the string `[Truncated]`. |
| A string in a free-form value | 1,024 characters | Cut. |

A cut string ends with `...`. Its full length is the limit. The other string limits are in the JSON Schema (`maxLength`).

### Event too large

The HTTP handler refuses a raw event of more than 1 MiB. After normalization, the event JSON can still be larger than 1 MiB. In that case, the worker removes these items in this order. It stops when the JSON is 1 MiB or smaller.

1. The `vars` of all frames.
2. `raw_stacktrace` of the event and of each exception.
3. `request.data`.
4. `extra`.
5. All breadcrumbs except the newest 10.
6. `pre_context` and `post_context` of all frames.
7. All contexts except `os`, `runtime`, `browser`, `device`, and `trace`.

If the JSON is still larger than 1 MiB, the worker drops the event and logs a warning.

## Fixtures

`tests/fixtures/events/` has one normalized event for each case:

| File | Case |
|---|---|
| `laravel-queue-job.json` | sentry-laravel: an exception in a queue job, with the job in `contexts.trace` and in a breadcrumb. |
| `js-browser-breadcrumbs.json` | @sentry/browser: an uncaught error with navigation, fetch, console, and click breadcrumbs. |
| `python-chained-exception.json` | sentry-python (Django): a chained exception with `vars`. |
| `node-unhandled-rejection.json` | @sentry/node: an unhandled rejection with a custom fingerprint. |
| `message-only.json` | A legacy client on `/store/`: a message with a template and parameters. |
| `rollbar-trace-chain.json` | pyrollbar: a `trace_chain` item. |
| `rollbar-js-trace-telemetry.json` | rollbar.js: a `trace` item with telemetry. |
| `rollbar-message.json` | rollbar-php: a `message` item. |
| `pii-scrubbed.json` | A sentry-laravel event after the default PII rules. |
| `rustybar-*.json` | The events of the golden batches of the protocol v1. `tests/fixtures/raw/pairs-v1.json` names the batch of each event. |

`tests/fixtures/raw/` has the raw input of 4 SDKs, and a sentry-laravel event with PII (`sentry-laravel-pii.envelope`, which gives `pii-scrubbed.json`). `tests/fixtures/raw/pairs.json` names the normalized event that each raw file must produce. It also gives the `received_at` value, the IP address of the HTTP client, and the content type. The default PII rules are on.

`tests/fixtures/payload/` has the same event, encoded by the PHP app of v0.2.0 (`message-only.v0.2.0.json.gz`) and by Rust (`message-only.rust.json.gz`). The Rust tests decode both files, so the payloads that v0.2.0 wrote stay readable.

### Use the golden pairs in an ingest test

1. Read `tests/fixtures/raw/pairs.json`.
2. For each pair, send the raw file to the endpoint with the given content type.
3. Set the server time to `received_at` and the client IP to `client_ip`.
4. Normalize and scrub the event.
5. Compare the result with the expected file as JSON values, not as text.

## Change the model

1. Change this document.
2. Change `docs/event-model.schema.json`.
3. Change the structs in `crates/ingest-core/src/model.rs`.
4. Add the field to at least one fixture in `tests/fixtures/events/`.
5. If the change touches a golden pair, change the expected file.
6. Run `cargo test --workspace`.

If the codec changes, run `cargo test --lib -- --ignored write_the_rust_golden_payload` at the repo root. This test writes `message-only.rust.json.gz` again.
