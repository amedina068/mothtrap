# The normalized event model

This document is the contract for the event JSON in `events.payload`. The ingest writes it. The dashboard reads it. The model is a subset of the [Sentry event payload](https://develop.sentry.dev/sdk/data-model/event-payloads/), with the same field names. The worker turns each event item of the ingest protocol v1 (`docs/ingest-v1.md`) into this model.

These files belong to the contract:

| File | Content |
|---|---|
| `docs/event-model.md` | This document: the fields and the rules. |
| `docs/event-model.schema.json` | The JSON Schema (draft 2020-12) of the model. |
| `crates/ingest-core/src/model.rs` | The serde structs of the model. |
| `crates/ingest-core/src/limits.rs` | The size limits in Rust. |
| `src/support/event_payload.rs` | The gzip codec of the column. The worker writes with it, and the dashboard reads with it. |
| `tests/fixtures/events/*.json` | Normalized events. Each one matches the JSON Schema. |
| `tests/fixtures/raw/` | The raw batches of the protocol v1 and the normalized events that they must produce. |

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
- The server reads half of a surrogate pair in the JSON of a batch, for example `\ud83d` alone, as `U+FFFD`. An SDK that cuts a text in the middle of an emoji sends such a half.
- The order of the keys in an object has no meaning.

## The fields

### Top level

| Field | Type | Required | Notes |
|---|---|---|---|
| `event_id` | string (UUID) | yes | If the event has no id, the worker makes a random UUID v4. |
| `timestamp` | time | yes | The time from the SDK. If the SDK sent no time, the worker uses `received_at`. `events.occurred_at` gets this value. |
| `received_at` | time | yes | The time when the server accepted the event. `events.received_at` gets this value. |
| `platform` | string | yes | The platform name, for example `php`, `javascript`, `node`, `python`, `rust`, `go`. If the SDK sent no platform, the value is `other`. |
| `level` | string | yes | `fatal`, `critical`, `error`, `warning`, `info`, or `debug`. See "Levels". |
| `logger` | string | no | The name of the logger. |
| `transaction` | string | no | The route, the job, or the task. |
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
| `debug_meta` | object | no | `{"images": [...]}`: the debug ids of the minified files. Each image has `type` (`sourcemap`), `code_file` (the URL of the file) and `debug_id` (a lowercase UUID). At most 100 images. Protocol 1.4 has it. For a file with two images, the first one stays. A bad image goes, and the event stays. |
| `source` | object | yes | The protocol and the route: `{"protocol": "rustybar", "endpoint": "batch"}` for the protocol v1. The value `rustybar` keeps the name of protocol 1.0, because the stored events have it. Stored events of v0.8.0 and older can also have `{"protocol": "sentry", "endpoint": "envelope" or "store"}` or `{"protocol": "rollbar", "endpoint": "item"}`. |

If an event has no message and no exception after normalization, the worker sets `message.formatted` to `<unlabeled event>`.

### `message`

| Field | Type | Notes |
|---|---|---|
| `formatted` | string | Required. The text that the dashboard shows. |
| `message` | string | The template before the SDK applied the parameters, for example `Retrying charge %s of %s`. |
| `params` | array | The parameters of the template. |

A `message` can be a string. The worker makes it `{"formatted": "<string>"}`. If `formatted` is missing, the worker copies the template into it.

### `exception.values[]`

The values are in chain order: the oldest exception first, the exception that the app raised last at the end. The issue title comes from the last value.

| Field | Type | Notes |
|---|---|---|
| `type` | string | The class of the exception. |
| `value` | string | The message of the exception. |
| `module` | string | The module or the namespace of the class. |
| `mechanism` | object | How the SDK captured the exception. |
| `stacktrace` | object | `{"frames": [...]}`. |
| `raw_stacktrace` | object | The minified frames of `stacktrace`, when the worker applied a source map. See "Source maps". |

Each value has `type`, `value`, or both. The worker drops a value with neither.

`mechanism` has these fields: `type` (required), `handled`, `synthetic`, `description`, `source`, `exception_id`, `parent_id`, `is_exception_group`, and `data`. The worker drops the other mechanism keys.

`source`, `exception_id`, `parent_id` and `is_exception_group` link the exceptions of an event (protocol 1.3, `docs/ingest-v1.md`, section 10):

- `source` is the attribute of the parent exception that holds this exception, for example `__cause__`, `__context__`, `cause` or `exceptions[0]`.
- `exception_id` is the position of the exception in the list of the SDK, newest first, from 0. `parent_id` is the `exception_id` of the parent exception.
- `is_exception_group` is true for a group of exceptions, for example an `ExceptionGroup` in Python or an `AggregateError` in JavaScript.
- If the exceptions have no `exception_id`, they are a chain: each exception is the cause of the next value in the list.

The grouping does not read these fields.

### `stacktrace.frames[]`

The frames are oldest first. The last frame is the frame that raised the exception. The protocol v1 sends the frames newest first, so the worker reverses them.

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
| `source_map_skipped` | boolean | True when the worker did not read the source map of the frame, because of the limit of one event. See "Source maps". With no such limit, the frame does not have the field. |

The worker drops the other frame keys, for example `raw_function`, `platform`, and `instruction_addr`.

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

### `user`

| Field | Type | Notes |
|---|---|---|
| `id` | string | A number id becomes a string. `events.user_id` gets this value. |
| `email` | string | |
| `username` | string | |
| `name` | string | |
| `ip_address` | string | If the SDK sent `infer_ip` and no IP address, the value is the IP address of the HTTP client. |
| `data` | object | The free-form `user.data` of the SDK. The worker drops the other keys of `user`. |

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

The worker applies these rules to a request:

- If `url` has a query string and the SDK sent no query, the worker moves the query string out of `url`.
- If `url` has a query string and the SDK sent a query, the worker removes the query string from `url` and keeps the query of the SDK.
- A query object becomes `key=value` pairs joined with `&`, in the order of the input. The worker percent-encodes them as a form.
- A header value that is an array becomes one string, joined with `, `.
- A list of `[name, value]` pairs becomes a map. The worker joins two values of the same name with `, `.
- A `cookies` string (`a=1; b=2`) becomes a map.
- The worker keeps the header names as the SDK sent them.
- If an event of a browser key has no `User-Agent` header, the worker adds the `User-Agent` of the HTTP call. The call comes from the browser of the visitor. The worker does not add a text of more than 1,024 bytes.
- The worker never adds the `User-Agent` of the HTTP call to an event of a server key, because that text names the SDK.

### `contexts`

`contexts` is an object of objects. The model has typed fields for 5 contexts. Each typed context also keeps the other keys that the SDK sent.

| Context | Typed fields |
|---|---|
| `os` | `name`, `version`, `build`, `kernel_version` |
| `runtime` | `name`, `version` |
| `browser` | `name`, `version` |
| `device` | `name`, `family`, `model`, `brand`, `arch`, `simulator` |
| `trace` | `trace_id` (32 hex), `span_id` (16 hex), `parent_span_id` (16 hex), `op`, `status`, `data` |

Each other key is a free context, for example `app`, `client`, `server`, or a context that the app sets.

The worker drops a context that is not an object. The worker writes `trace_id`, `span_id`, and `parent_span_id` in lowercase. It drops an id that is not hex of the correct length.

`contexts.browser` exists only when the SDK sends it. The worker does not write the client of the `User-Agent` header into `contexts`. See "The client of the visitor".

### `tags`

A tag value that is not a string becomes a string. If a key has more than 64 characters, the worker drops the tag.

An event keeps at most 200 tags. The worker keeps the first ones, in the order that the SDK sends them. It always keeps the tags that the server reads: `environment`, `release`, `browser`, `os` and `device`. If the worker drops tags for this limit, `contexts.mothtrap.tags_omitted` has the number of them. A key that comes two times counts one time.

The limit exists because each tag is a row in `event_tags`, and the browser key of a project is public. A tag is for a value that a person searches. For other data, use `extra`.

### The client of the visitor

`ingest_core::client` reads the browser, the system and the device from the `User-Agent` header of `request`. It uses the header after the PII rules, so a filtered header gives nothing.

The issue page, the REST API and the MCP answers have the values in `event.client` of one full event. A list of events does not have them.

| Value | Example |
|---|---|
| `browser` | `Chrome 143` |
| `os` | `iOS 18.2` |
| `device` | `iPhone` |

- **When.** The server reads the header each time that it shows an event. The payload does not have the values. Thus an old event has the values too. A value that is not known is `null`.
- **The grouping.** The hash of an issue does not use these values.
- **The filter and the tag summary.** The worker also stores the names with no version, for example `Chrome`, `iOS` and `iPhone`. The filters `browser:Chrome`, `os:iOS` and `device:iPhone` find them, and the tag summary of the issue page shows them. If the app sends a tag `browser`, `os` or `device`, that tag wins for the event. An event from before this version has no stored names.
- **The limit of the filter.** The filter finds at most 100 browsers, 100 systems and 100 devices of an issue. The tag summary has no such limit.
- **Bots and libraries.** `browser` can also be a bot, for example `Googlebot`, or an HTTP library, for example `curl 8`. A bot has no system and no device, because it copies them from a phone.
- **Browsers in apps.** `browser` is the name of the app, for example `Instagram 345`. For an app that is not known, it is `Android WebView` or `WKWebView`.
- **Other Chromium browsers.** If a Chromium browser is not in the list of the parser, `browser` shows it as `Chrome`.

A browser hides some facts. Then the value has no version, or it is `null`:

| Header | Value |
|---|---|
| Windows 10 and Windows 11 give the same text | `Windows` |
| macOS 11 and later give `10.15.7` | `macOS` |
| Chrome on Android gives `Android 10; K` | `Android`, no device |
| Safari 26 and later on iOS give `18_7` or a near version | `iOS` |
| An iPad gives the text of a Mac, the default of iPadOS | `Safari` and `macOS`, no device |
| "Desktop site" on Android gives the text of a computer | `Linux`, no device |

A header that is not known gives `null` for the three values. The parser does not read a header of more than 1,024 bytes.

### `sdk`

| Field | Type | Notes |
|---|---|---|
| `name` | string | Required. For example `mothtrap.php.laravel`. |
| `version` | string | |
| `integrations` | array of strings | |
| `packages` | array of `{name, version}` | |

## Levels

The worker maps the level of the event and of each breadcrumb with this table.

| Input | Model |
|---|---|
| `fatal` | `fatal` |
| `critical` | `critical` |
| `error` | `error` |
| `warning`, `warn` | `warning` |
| `info`, `log` | `info` |
| `debug` | `debug` |

The comparison ignores case. If an event has no level or an unknown level, the level is `error`. If a breadcrumb has no level or an unknown level, the level is `info`.

## The protocol v1 input

The route `POST /api/ingest/v1/batch` receives a batch of the ingest protocol v1. The worker reads the `data` object of each `event` item. `docs/ingest-v1.md`, section 13, gives the full map. `source` is `{"protocol": "rustybar", "endpoint": "batch"}`.

These rules apply now:

- `event_id` is the `id` of the item, in lowercase. If the item has no `id`, the HTTP handler makes a random UUID v4.
- `timestamp`, `level`, `platform`, `logger`, `transaction`, `server_name`, `release`, `dist`, `environment`, `tags`, `extra`, `fingerprint` and `modules` keep their names in the model. "Size limits" gives their limits.
- `message.formatted` maps to `message.formatted`. `message.template` maps to `message.message`. `message.params` maps to `message.params`.
- The SDK sends `exceptions` and each list of `frames` newest first. The worker reverses each list to oldest first, and keeps the newest 10 exceptions.
- `exceptions[].message` maps to `exception.values[].value`. `mechanism` keeps `type`, `handled`, `synthetic`, `source`, `exception_id`, `parent_id`, `is_exception_group` and `data`.
- `frames[].file`, `line`, `column` and `context.pre`, `context.line`, `context.post` map to `filename`, `lineno`, `colno`, `pre_context`, `context_line` and `post_context`.
- The `sdk` object of the batch goes into each event. If the batch has no `sdk`, the event gets `{"name": "unknown"}`.
- `breadcrumbs` keep their order (oldest first) and the newest 100. A breadcrumb with no `type` gets `default`. A breadcrumb with no `level` gets `info`.
- `user.id` is always a string. When `user.infer_ip` is true and `user.ip_address` is missing, `ip_address` is the client address of the HTTP request. The model does not keep `infer_ip`. Other keys of `user` are dropped. `user.data` keeps the free-form data.
- `request.body` maps to `request.data`. `request.query` maps to `request.query_string`. An object gives form-encoded `key=value` pairs joined with `&`, and a list value gives one pair for each value (`items=12&items=15`). A string loses one leading `?`. A query string in `request.url` moves to `query_string` when `query` is missing.
- `contexts.os`, `runtime`, `browser` and `device` get their typed fields. Each other context that is an object is a free context. The server drops the `mothtrap`, the `rustybar` and the `trace` contexts of the SDK. The top-level `trace` object becomes `contexts.trace`, with only `trace_id`, `span_id` and `parent_span_id`.
- `contexts.mothtrap` holds the facts of the server: `clock_skew_seconds`, `request_body_omitted` (the `request.body_omitted` of the SDK), `tags_omitted` (see "`tags`") and `values_omitted` (see "The values of a very large event"). The events that the server stored before v0.5.0 have these facts in `contexts.rustybar`. The dashboard, the API and the MCP servers show each context as it is stored, so both names show.
- The clock correction: when `sent_at` of the batch and `received_at` differ by more than 60 seconds, the worker moves `timestamp` and each breadcrumb `timestamp` by the difference. `clock_skew_seconds` is an integer: `received_at` minus `sent_at`, in whole seconds, with the fraction dropped. A positive value means that the clock of the client is behind. If a time is before the year 0001 or after 9999-12-30T22:00:00Z, the event gets `received_at`. The app cannot read a later time from the database.
- The module rule of JavaScript frames: in an event with `platform = javascript`, a frame with no `module` gets the path of its `abs_path` (else `filename`) with no origin, no query and no content hash. The content hash follows a `-` or a `.` at the end of the file name. It is 8 to 32 lowercase hex characters with a digit (webpack), or 8 characters of `A-Za-z0-9_-` with a digit or an uppercase letter (Rollup, Vite, esbuild). `https://shop.example.com/build/assets/app-3f9c2a1b.js` becomes `build/assets/app.js`. A frame of an inline script gets the path of its page (see "Grouping").
- The normalizer drops each field that the protocol does not define.

## PHP 8.4 closure names

PHP 8.4 and later put the place of a closure into its name. Examples:

- `Illuminate\Pipeline\Pipeline::{closure:Illuminate\Pipeline\Pipeline::carry():194}`, a closure in a method.
- `{closure:{closure:/srv/app/routes/web.php:13}:21}`, a closure in a closure in a file.

PHP 8.3 and older name each of these `{closure}`. A line number or a deploy folder in the name changes with a vendor upgrade or a new release folder.

The fingerprint and the secondary hash read each `{closure:…}` as `{closure}`. A nested name is one `{closure}`. A name that the ingest cut, with no closing brace, is `{closure}` to its end. So PHP 8.3 and PHP 8.4 names give the same fingerprint. The stored event keeps the names that the SDK sent.

The culprit keeps the closure name, but a file path in it becomes relative to the project folder, for example `{closure:{closure:routes/web.php:13}:21}`. The project folder is the part of `abs_path` before the relative `filename` of a frame. If no frame gives the folder, or the path is outside it, the culprit shows the basename of the path. `abs_path` keeps the full path.

## The issue lookup

The worker finds the issue of an event in this order:

1. The issue with the fingerprint of the event.
2. The issue with the secondary hash of the event.

If no issue matches, the worker makes a new issue.

Mothtrap v0.8.0 and older had two more steps: a fallback for the fingerprints of v0.3.3, and a bridge for the frame names of rollbar-php. v0.9.0 removed both steps. Thus an issue that still has a fingerprint of v0.3.3 does not get the next event of its error. That event makes a new issue. An issue of a Rollbar SDK also does not get the events of a Mothtrap SDK.

## Stored events of v0.8.0 and older

Mothtrap v0.8.0 and older also accepted the Sentry and Rollbar SDKs. The stored events of these SDKs have `source.protocol` = `sentry` or `rollbar`. They stay in the database, and the dashboard shows them as they are. The ingest of v0.9.0 and later writes only events of the protocol v1.

## Source maps

A build or a CI job uploads the source maps through `/api/v1` (`ARCHITECTURE.md`, "Source maps"). The worker applies them after the normalization and before the PII scrubber and the grouping.

- A frame gets a lookup when its `abs_path`, else its `filename`, with no query and no fragment, ends with `.js`, `.mjs`, `.cjs` or `.jsx`.
- If `debug_meta` has an image whose `code_file` is the URL of the frame, the worker looks for the map of the project with this debug id. The release has no part. When more maps have the id, the map of the last build wins.
- With no such map, the map of a frame is the map of the release of the event whose `source_file` is the full URL, then `~/` and the path of the URL.
- The worker looks up the token at `lineno - 1` and `colno - 1`. A position has no source in two cases:
  - Its token has no source.
  - The map comes from the debug id, and the position has no token: the line has no token, or the position is before the first token of its line. Such a map is of exactly this file.
- When the map comes from the release and the name of the file, it can be of another build. So a position with no token stays as the event sent it.
- A frame whose position has no source is code of the bundler when it obeys the two conditions below. An example is the code that Vite 8 puts around each `import()`. The worker sets `in_app` to false and changes no other field. The frame does not decide the issue (see "Grouping").
  - Its function has no name, or it is the start of an async call in Firefox (`promise callback*load`).
  - A newer frame of the same stack trace is in-app and has a source in its map.
- In all other cases, a frame whose position has no source stays as the event sent it. When a plugin of a build changes a module and gives no map, the map has no token for the module. The code is of the app, so a person must see the frame. A newer frame of a library (`node_modules`) is not sufficient, because a module of the app can call a library too.
- Vite and Rolldown make no map for the files that have only their own code. So a script at a URL with no map is also code of the bundler when its name is `preload-helper`, `modulepreload-polyfill` or `rolldown-runtime` with a content hash, for example `preload-helper-Cz78mqem.js` or `preload-helper.Cz78mqem.js`. With no content hash, the file can be of the app, so the frame stays.
- A frame with a token gets the original `lineno` and `colno`. `filename` and `module` get the source path of the map with no `webpack://<name>/`, `webpack:///`, `vite://`, `./` or leading `../`. `abs_path` keeps the URL of the bundle. A path with a `node_modules` folder sets `in_app` to false.
- `function` gets the name of the token at the call site of the caller frame (the frame before it). With no such name, the minified name stays.
- `pre_context`, `context_line` and `post_context` come from `sourcesContent`: 5 lines on each side.
- When the map has the original source, the worker also reads the names of the functions and the classes around the line. The grouping and the culprit use them. The stored event does not have them.
- A frame of the bundle with no token gets the module rule of JavaScript frames (see "The protocol v1 input"), so the grouping does not change with the content hash.
- A stack trace with at least one changed frame keeps its minified frames in `raw_stacktrace`. A raw frame has only `filename`, `abs_path`, `module`, `function`, `lineno`, `colno` and `in_app`.
- For one event, the worker uses at most 50 MB of map files. The first map always parses. Each different map of the event counts one time, also when it is in the memory of the worker. Thus the result does not depend on the memory. A frame whose map does not fit stays as the event sent it, with `source_map_skipped`.
- With no map, the frames do not change, and the event has no `raw_stacktrace`. The only exception is the `in_app` of the files of the bundler.

The grouping reads the changed frames. An issue of minified events from before the upload does not join the issue of the new events.

## In-app frames

If a frame has `in_app`, the worker keeps the value. Only a source map and the files of a bundler can change it to false (see "Source maps"). If a frame has no `in_app`, the worker sets it with this rule. A frame is not in-app when its `abs_path`, or else its `filename`, matches one of these conditions:

- The path contains `/vendor/`, `/node_modules/`, `/site-packages/`, or `/dist-packages/`.
- The path starts with `/usr/lib/` or `/usr/local/lib/`.
- The path starts with `<` (for example `<frozen importlib>`) or with `node:`.

A frame of an event with `platform` `python` is also not in-app when its path matches one of these conditions. The worker reads `\` and `/` as the same separator.

- A folder of the path is `site-packages` or `dist-packages`, also on Windows (`C:\app\.venv\Lib\site-packages\flask\app.py`).
- A `lib` or `lib64` folder contains a `pythonX.Y` folder, for example `python3.12` or `python3.13t`. This is the standard library and the packages of pyenv, uv, Homebrew, conda and a virtual environment (`/home/ana/.pyenv/versions/3.12.4/lib/python3.12/json/decoder.py`).
- The path is a Windows path (it starts with a drive letter, or it contains `\`), and a folder of the path is `Lib`. The comparison uses the case. This is the standard library of the python.org installer, pyenv-win and conda (`C:\Python312\Lib\json\decoder.py`).
- A folder of the path starts with `<frozen`, for example `<frozen importlib._bootstrap>`.

The Python conditions apply only to `python` events, so the frames of other platforms keep their fingerprints. A Windows app with its own `Lib` folder gets frames that are not in-app. Such an app can send `in_app` with the `in_app_include` option of the Python SDK.

A frame of an event with `platform` `rust` is also not in-app when its `abs_path` or its `filename` matches one of these conditions. The worker reads `\` and `/` as the same separator.

- The path is of the standard library: it starts with `/rustc/<hash>/library/` or `/rust/deps/`, or it contains `/rustlib/src/rust/library/`.
- The path has a folder of Cargo: `registry/src/<index>-<hash>/` or `git/checkouts/<repository>-<hash>/`. The hash has 16 hexadecimal characters. Without the hash, the path is of the app, for example `crates/registry/src/lib.rs`.
- A folder of the path is `vendor`.

A release build of Rust can have no debug information. Then a frame has only `function` and `module`, and the worker reads the crate in `module`. The frame is not in-app when the crate is `std`, `core`, `alloc`, `mothtrap`, or one of these runtime and web crates: `actix_http`, `actix_rt`, `actix_server`, `actix_service`, `actix_web`, `anyhow`, `axum`, `axum_core`, `futures_core`, `futures_executor`, `futures_util`, `h2`, `hyper`, `hyper_util`, `rayon`, `rayon_core`, `rocket`, `tokio`, `tokio_util`, `tonic`, `tower`, `tower_http`, `tower_service` or `tracing`. The module of a method can name a type and a trait. If one of them is of the app, the frame is in-app, for example `<alloc::vec::Vec<T> as shop::Total>`.

A frame of an event with `platform` `go` is also not in-app when its `filename`, or else its `abs_path`, matches one of these conditions:

- The path starts with `$GOROOT/`, for example `$GOROOT/src/net/http/server.go`. The Go SDK writes the text `$GOROOT` in place of the folder.
- A folder of the path has the version of a module, for example `github.com/gin-gonic/gin@v1.10.0/context.go`.
- A folder of the path is `vendor`.

The Rust conditions apply only to `rust` events, and the Go conditions apply only to `go` events. When a person installs an app with `cargo install`, the source of the app is in the folder of Cargo. So its frames are not in-app. Such an app can send `in_app` with the `in_app_include` option of the Rust SDK.

A frame is also not in-app in these two cases:

- **An entry script.** The file only starts the framework, so it is in each stack and tells nothing about the fault. For `php`, the files are `artisan`, `public/index.php` and `frankenphp-worker.php`. For `python`, the files are `manage.py`, `wsgi.py` and `asgi.py`. The rule applies to the code outside each function, and to `main` in `manage.py`. A function in the same file stays in-app, for example a route in `wsgi.py` or a closure in `public/index.php`.
- **A native frame.** The frame has no `file`, no `abs_path` and no `module`, for example `JSON.parse`.

A native frame is never the culprit of an issue.

All other frames are in-app.

## Grouping

`ARCHITECTURE.md`, "Grouping", tells how the ingest finds an issue. This section gives the default hash.

If the event has an in-app frame, the hash has these parts for each exception, newest frame first:

- The type. An anonymous PHP class has no path: `RuntimeException@anonymous`.
- For each in-app frame, the place and the function. A repeated frame counts one time, so the depth of a recursion does not change the hash. Line numbers do not count.
- The place is the module, or the path of the file relative to the project. A path has no number or commit of a release folder (`releases/20261224/`). A JavaScript bundle at a URL has no content hash in its name. A file of a server keeps its full name. The path of a library starts at its last `node_modules/`, so it does not have the version that pnpm and Yarn put there. The Python modules `__main__` and `__mp_main__` are not a place, so the path counts.
- The function is the name in the frame. If a source map gives the original source, the function is the names of the function and the classes around the line, for example `CartStore.load`.
- A function with no name in the code gives its source line, and the line that opens the function when the event has it. Examples are `<anonymous>`, a PHP closure, `<lambda>`, `Timeout._onTimeout`, a method of an anonymous class, the code outside each function, and a minified name that a source map did not resolve. A source line of more than 300 bytes is the output of a build, so it does not count.
- If the newest in-app frame has no function name and no source line, the normalized message. The same applies to a function name of 1 or 2 characters in a script of a browser with no source map, because a build gives such a name to many functions. It also applies to each PHP fatal error with no function name, because a memory limit and a time limit can stop the same line.

`secondary_hash` has the same parts with all the frames.

The events with `platform` `rust` or `go` have more rules:

- **The message.** An error of these languages keeps no stack, so its frames are the frames of the capture call. Thus all the errors of one central error handler have the same frames. So the normalized message of each exception is in the hash and in `secondary_hash`. A panic has its exact stack, so an exception with the `mechanism.type` `panic` does not get this rule.
- **The message of a group.** `errors.Join` of Go writes the messages of its members in the order in which the tasks ended. So the message of an exception group does not count when the event has its members. The messages of the members count.
- **Go closures.** The compiler gives a number to a closure, and the number changes when a person adds another closure. The hash has the name with no number: `(*Server).handle.func2.1` and `(*Server).handle.func2.func1` become `(*Server).handle.func.func`. The same applies to `.gowrap1`, `.deferwrap1`, `-range1` and `init.0`. The mark `-fm` of a method value goes away.
- **A Go closure has no name of its own.** With no number, all the closures of one function have the same name. So a closure also gives its source line, as each function with no name does. If the newest in-app frame is a closure with no source line, the normalized message is in the hash, also for a panic.
- **Rust closures.** The compiler writes `{{closure}}` or `{closure#0}`. The hash has `{closure}` for the two forms. The code of an `async fn` is in a closure, so the closures at the end of a name do not count: `pay::{closure#0}` is `pay`. A name with only closures is a function with no name.

If the event has exceptions but no in-app frame, the hash has the type, the normalized message, and the place and the function of each frame. There is no `secondary_hash`.

The code of a bundler (see "Source maps") is not in-app, and the next build can put it into another file. So its frames count only in `secondary_hash`. If all the frames of an event are in the files of a bundler, the hash has the type and the normalized message. Two errors with a different type or message are thus two issues.

An inline script is a `<script>` in the HTML of a page, or an attribute such as `onclick`. A browser gives its frame the URL of the page. A frame of a `javascript` event is of an inline script when it obeys all these conditions:

- The frame has no `module` from the SDK, or its `module` is the path of the URL.
- If the frame has `abs_path` and `file`, they are equal.
- The URL of the frame (`abs_path`, else `file`) has the scheme, the host and the port of `request.url`. The paths can be different, because a router can change the URL of the page with no load.
- The last part of the URL has no extension of a script: `.js`, `.mjs`, `.cjs`, `.jsx`, `.ts`, `.mts`, `.cts`, `.tsx`, `.vue`, `.svelte`, `.astro` or `.wasm`.
- The URL is not a path of the Vite dev server: `/@vite`, `/@react-refresh`, `/@id` or `/@fs`.
- The path of the URL has at most 256 characters.
- A source map did not change the frame.

The place of such a frame is the same for each page, so one error of a layout is one issue. If the newest in-app frame is of an inline script, the normalized message is always in the hash. The name of the function is not sufficient, because each page can have its own `init`. The column of each inline frame is in the hash too, because many scripts give the same message. The line is not, because it changes with the HTML before the script. A script with no extension from another origin keeps its module, for example `https://www.googletagmanager.com/gtag/js`.

If the event has no exception, the hash has the normalized message.

If the event has an exception group, the order of the exceptions and a copy of an exception do not change the hash. The title and the culprit come from the first cause of the group, because each group has the same type and message.

The normalized message has a placeholder for each number, UUID, id, IP address, time, duration and email, and for the path of a URL. The query of a path with no host goes away: `/v1/search?q=shoes` becomes `/v1/search`. The message has at most about 2,048 characters, so a difference after them does not count. An id is a random text, for example a ULID, a nanoid or the end of `cus_NffrFeUfNV2Hib`.

The data that a library writes into its message also gets a placeholder. The column, the table and the name of the key stay:

- The values of an SQL statement: `where "email" = <value>`, `values <value>`, `in <value>`. In a message of Laravel, the values have no quotes.
- The parameters of a query: `[parameters: <value>]` of SQLAlchemy, `with params <value>` of Doctrine, `PARAMS = <value>` of Django and the last line `params:` of Drizzle.
- The row of a database error: `Key (email)=(<value>)`, `Failing row contains (<value>)`, `Duplicate entry <value> for key`, `Incorrect integer value: <value>` and `invalid input syntax for type uuid: <value>`.
- The value of a Mongoose cast error: `Cast to ObjectId failed for value <value>`.
- The input of a validation error: `'input': <value>` and `input_value=<value>` of Pydantic.

These texts stay, because they can be the cause:

- A quoted text with no space: `column "price"`, `'config/mail.yml'`, `{"error":"card_declined"}`. A quoted text with a space is data, so it gets a placeholder.
- The property of a JavaScript message: `(reading 'price')`, `(evaluating 'order.total')`, `can't access property "total"`.
- A host name, also the host of a URL: `https://pay.example.com/<path>`. A counter in it is data.
- A port below 32768 in a URL, after an IP address, after a host name with a `:`, and after the word "port": `127.0.0.1:5432`, `localhost:6379`. The system gives the higher ports to the clients, so they get a placeholder. In a text with no scheme, a host name is `localhost` or has a known end such as `.com`, `.internal` or `.local`. For another name, for example `redis:6379`, the name stays and the port gets a placeholder.
- A number of 1 to 3 digits after a word that means a code: `exit code 137`, `error #418`, `signal 9`, `[Errno 111]`, `exit_code=1`. A longer number after such a word is data, for example the code of a coupon.
- An HTTP status of an error: `returned 404`, `failed with 500`, `500 status`, `Response [403]`, `404 Not Found`, and in Spanish `respondió 404` and `falló con 500`. A count such as `with 500 items` is data.
- One digit in a name: `Http2Session`, `S3`, `utf8mb4`, `HTTP/2`, `address_2`, `worker-3`, `db1.example.com`.
- The size in the name of a technology: `sha256`, `sha-256`, `base64_decode`, `Int32Array`, `utf-16`, `x86_64`.

A number of 2 digits or more in another name is a counter, so it gets a placeholder. `job42`, `user_1234`, `web-12.example.com` and `ip-10-0-3-17` become `job<num>`, `user_<num>`, `web-<num>.example.com` and `ip-<num>-<num>-<num>-<num>`. The random parts of the name of a Kubernetes pod are one id: `api-7d9f8b6c5-x2x4z` becomes `api-<id>`.

Known limits:

- A script with no extension on the origin of the page counts as an inline script, for example `/scripts/loader`. Two errors with a different type, message or column are still two issues.
- When a minifier puts the HTML and the script on one line, the column of an inline script can change with the page. Then each such page has its own issue. A change of the text before the script on its line does the same.
- A browser key is public, so a visitor can take some browser issues from before the upgrade to version 3. The visitor sends an inline frame with the same path or the same URL, and a `request.url` that agrees. The issue then takes the hash of this event. The next event of the real error makes a new issue with an alert. The visitor can do this again after each new mute. If you discard the error, its events stay discarded.
  - It applies when the path or the `module` of the frame has no extension of a script and the frame was not of an inline script. This is usually a script of another origin: `https://www.googletagmanager.com/gtag/js`, `https://js.stripe.com/v3/` or a `.php` loader. It is also a source of a source map with no such extension, and an event with no `request.url`.
  - It does not apply to an issue of version 2 that has only script files, for example `cart.js`, or to an issue of the server.
- When an event has no `request.url`, its inline scripts keep the path of their page, so each page has its own issue.
- The browsers have different messages for one fault, for example Firefox and Chrome. So one error of an inline script can have one issue for each browser engine.
- With no source map, each build of a minified bundle can give a new name to a function. Then the error makes a new issue. A server bundle with a hash in its file name, for example `cart-BSAFX8RB.js`, also makes a new issue for each build. Upload the source maps to prevent this.
- When a function moves to another file, its next error makes a new issue.
- When a plugin of a build gives no map for a module, a function with no name in this module counts as code of the bundler if it calls a function of the app with a source. The frame stays in the full stack trace.
- When the newest frame has no source, the code of a bundler counts as code of the app. An example is a CSS file that did not load for an `import()`. If the next build moves this code to another file, or gives its functions other short names, the error makes a new issue. Firefox shows this case most, because it gives more frames of this code.
- When the source maps have no debug ids, a position with no token counts as code of the app. An example is the code of a bundler in a build with `minify: false`. Use the plugin `@mothtrap/vite` to prevent this.
- When a library update adds, removes or renames a library frame, an error with no in-app frame makes a new issue.
- When you edit the source line of a function with no name, the next event makes a new issue.
- When two functions with no name have the same type of error, the same source line, the same line that opens the function and the same file, their errors are one issue. The event has 5 lines above the source line, so a route that opens more than 5 lines above does not count when there is no source map.
- A browser key is public, so a visitor can send an event with the type and the message of a server error. When the server error has no in-app frame, or no frame at all, the two events go into one issue.
- The code outside each function of one script has no function name. Two errors with the same type and the same source line in one script are one issue.
- Two errors with no in-app frame, with the same library frames and the same message, are one issue. For example, two jobs that fail with the same message in the framework.
- A message with a variable name of one word makes one issue for each name, for example `User 'ana' has no role`. The same applies to a host name that a visitor sends, for example in the header `Host`. Send a `fingerprint` to join them.
- One digit stays, so a counter from 0 to 9 at the end of a name can make 10 issues, for example `worker-3` and `worker-7`. Two names that differ only in a number of 2 digits or more are one name, for example the columns `address_10` and `address_11`, or the codes `E0277` and `E0308` with the same text.
- For Rust and Go, a text that changes in the message of an error makes more issues than for the other platforms, because the message is always in the hash. In Go, the message of an error usually has the message of its cause too. Send a `fingerprint` to join them.
- A Go server with its source files sends source lines, and a server with only the binary does not. So a panic in a closure can have one issue for each of them.
- The Rust SDK sends a closure with the name of the function around it. So two panics with the same type in two closures of one function are one issue.
- Two paths of one host are one issue when the message is the only fact, for example `Request to https://api.example.com/<path> failed`.

## PII rules

The scrubber runs after the normalization and before the worker writes the event. When `projects.scrub_defaults` is true, the scrubber applies the default rules. The scrubber puts the string `[Filtered]` in place of each value that it removes. The key stays.

1. **Headers.** The values of `Authorization`, `Proxy-Authorization`, `Cookie`, and `Set-Cookie` become `[Filtered]`. The comparison ignores case. An empty value stays.
2. **Cookies.** Every value of `request.cookies` becomes `[Filtered]`. An empty value stays.
3. **Sensitive keys.** The full value of a matching key becomes `[Filtered]`, also when it is an object, an array, or a number. A value that is `true`, `false`, `null`, or empty is not a secret, so it stays. The texts `"true"`, `"false"`, and `"null"` also stay. Before the match, the scrubber changes the key to lowercase and puts `_` in place of each `-` and each space. It also splits the words of a camel case key. So `X-Api-Key`, `Client Secret`, and `userOTPCode` match. A key matches in one of five ways:
   - The form contains one of these words: `password`, `passwd`, `pwd`, `passphrase`, `passcode`, `contrase`, `secret`, `token`, `auth`, `credential`, `cookie`, `session`, `sessid`, `csrf`, `xsrf`, `jwt`, `bearer`, `signature`, `cvv`, `api_key`, `access_key`, `private_key`, `encryption_key`, `license_key`, `access_code`, `security_code`, `verification_code`, `recovery_code`, `backup_code`, `mfa_code`, `2fa_code`, `two_factor_code`, `one_time_code`, `login_code`, `sms_code`, `otpcode`, `credit_card`, `card_number`. A word also matches with no `_`, for example `apikey`.
   - One part of the form starts with `ssn` or `dsn`, or the form has one of these words at its end or before `url`, `enc`, `id`, or a character that is not a vowel. So `user_ssn`, `customerssnnumber`, and `mysqldsn` match, and `className` and `goodsName` do not.
   - One part of the form is `sig`, `otp`, `pin`, `sid`, `cvc`, `cvcs`, `ccnumber`, `totp`, `nip`, or `clabe`. The parts are split at `_`, `.`, `[`, and `]`. So `otp_code` and `user[pin]` match, and `footprint` and `design` do not.
   - The last part of the form is `pass` or `dbpass`. So `db_pass` matches, and `pass_rate` does not.
   - The full form, or its last part after `.`, `[`, or `]`, is `code`, `key`, or `clave`. So `user[code]` matches, and `status_code` does not. `code` and `key` match only in a request: the query, the form, the body, the URL, the headers, and `request.env`. The next list gives the exceptions.

   In the data that the app writes, `code` and `key` often tell the cause of an error, for example `code: "card_declined"` or `key: "s3/a.csv"`. This data is `contexts`, `extra`, `tags`, breadcrumb `data`, frame `vars`, `user.data`, and the text of a message. There, the two keys match only in these cases:
   - The object and the key together are a sensitive name, for example `{"api": {"key": "x"}}` and `mfa.code`.
   - The object has the parameters of a request: `query`, `query_string`, `form`, `form_data`, `post_data`, `request_body`, `_GET`, `_POST`, and similar names. There, a `code` that looks like a cause stays, for example `card_declined` or `E_TIMEOUT`. A cause has two or more words with `_`, `-`, or `.` between them.
   - The object has the data of a request: `post`, `get`, `input`, `params`, `payload`, or `body`. There, `code` matches when its value has 4 to 8 digits only, or when its value has the form of a token.
   - The object has one of the names of the last two items, and `code` is next to `state`. An OAuth server sends the two keys together.
   - The text has a URL or a query, for example `/login?code=x` or `code=x&state=y`.
   - `code` is next to `grant_type`, `redirect_uri`, or `code_verifier`. These names tell that it is an OAuth code.

   In an object with the name `response`, `error`, or `exception`, the names `post`, `query`, and the other names of a request have no effect. So each `code` in `error.body` stays. The last word of the name counts, so `apiError` is the same as `error`. If this object has a `request`, a `req`, or a `config`, the names have their effect again in it.

   A value has the form of a token when it has 8 or more characters and no white space. In one part of the value, letters and digits must change 3 or more times. So `a1b2c3d4` is a token, and `E1001` and `HTTP_404` are not.

   An object with the name `session` or `auth` stays, and the scrubber applies the rules to each of its fields. A text, a number, or a list with this name becomes `[Filtered]`. In such an object, the fields `value`, `hash`, `data`, `payload`, `basic`, and `digest`, and the `id` of a session, are also sensitive. The fields `access` and `refresh` are sensitive when their value has the form of a token. The same rule applies to the fields of an object such as `tokens` when the project allows its name.

   If the name of an object has more than 64 bytes, these rules read it as an empty name. So a long name does not take more time.

   In an object `session` or `auth`, a key is also sensitive when its last word is `senha`, `mdp`, `llave`, `firma`, `private`, `signing`, `seed`, `mnemonic`, `salt`, `reset`, `magic`, `codes`, `backup`, `ticket`, `nonce`, `remember`, `answer`, `pat`, `verifier`, `assertion`, `hmac`, or `recovery`. `remember_me` and `remember_web` are the same as `remember`, also with a SHA-1 after them. A boolean stays. This rule applies at each depth in the object.

   The rules also look at the fields of an object with the name `authStore` or `sessionStore`. An object with the name `authState`, or with the last word `pin`, becomes `[Filtered]`.

   A sensitive key with more than 256 bytes has no usual name, so its value becomes `[Filtered]`.

   These usual keys stay:
   - A key with one of the ends in `USUAL_ENDS`, or with one of the names in `USUAL_NAMES` (`crates/ingest-core/src/scrub/keys.rs`). For example, `token_type`, `authProvider`, `session_driver`, `AUTHENTICATION_BACKENDS`, `token_id`, and `auth_url`. The value can also be a list or an object. If the value is a long random text, it becomes `[Filtered]`, but not under a name with the end `_id` or `_sid`. The text rules still read the value. The end `_app` stays only after `auth`, `oauth`, `session`, `authentication`, or `authorization`, because `password_app` is a password.
   - A usual end after the name of a value that a person selects: `password`, `passwd`, `pwd`, `passphrase`, `passcode`, `secret`, `pin`, `otp`, `cvc`, `clave`, `senha`, and similar names. Such a value does not look random. So it stays only when it has the form that the end tells. For example, `password_attempts` keeps a number, `password_updated_at` keeps a date, and `password_type` keeps a word of lowercase letters. `password_enabled` keeps `true`, `1`, or `no`. `password_error` keeps a message. `true`, `false`, and `null` stay for each end. `password_check` is a password. `cvc_check` keeps only `pass`, `fail`, `unavailable`, and `unchecked`.
   - `authenticator` and `authenticators` when the value is a usual word or a list of usual words, for example `form_login`.
   - A number under a key that has the word `tokens`, for example `max_tokens: 4096` or `ratelimit_tokens_remaining`. If the key also has the word `reset`, a duration such as `6m0s` or a date also stays. `tokens` does not stay.
   - A number, or an object with only numbers, under a key with the end `_usage` or `_tokens_details`, for example `token_usage`.
   - `eos_token`, `bos_token`, and `pad_token` when the value is a mark such as `<s>` or `[PAD]`, or a usual word.
   - A value of a configuration with the form that the end tells: a number for `_length`, a number, a duration, or a date for `_ttl` and `_expiration`, and a flag for `_secure`. `_algorithm` keeps the name of an algorithm, and `_store` keeps the name of a store, for example `redis`, or the name of a class.
   - A key with a dot in place of `_`, for example `session.timeout`. The names with the end `_id` need the `_`.
   - A message or a rule of a validation in an object with the last word `errors`, `rules`, `messages`, `validation`, or `failed`. A message is a text with 3 or more words, for example `errors.password: ["The password is too short."]`. A rule is a text such as `required|min:8`. Under `errors`, `messages`, and `validation`, a message can have two words, for example `Too short` or `Session expired.`. It starts with a capital letter, and it has no digit and no symbol. A list of these texts also stays. Any other value in such an object obeys the rules of its key.
   - `author`, `authors`, `authored`, `authoring`, `authority`, and `authorship`. `authorization` and `author_token` do not stay.
   - `authentic`, `authenticity`, `possession`, `assessId`, `secretary`, `secretaria`, `secretario`, and `secretariat`. `authenticated`, `posSession`, and `secretary_token` do not stay. `tests/fixtures/scrub/short-words.json` has the full table.
   - `token`, `tokens`, `session`, or `sessions` before a last word `count`, `limit`, `lifetime`, `minutes`, or `seconds`, for example `token_count`.
   - `boarding_pass`.
   - `code` in an object with the name `country`, `currency`, `postal`, `zip`, `error`, `errors`, `status`, or `exception`, for example `errors[0].code`. `key` in an object with the name `sort` or `cache`.
4. **Card numbers.** In a string, a card number becomes `[Filtered]`. A card number has the first digits of a card brand, a length of that brand (13 to 19 digits), and a correct check digit (Luhn). One space or one hyphen between two digits is part of the number. A card number starts and ends at a group of digits, so a part of a longer number does not match. The digits of a UUID stay. A number of 15 digits stays when its key has the word `imei`, because the number of a phone can look like a card number. A number that starts with 94 must not have more digits before or after it. The number of a parcel in the United States has this form. In `user.data`, a number with `+` before it and at most 15 digits is a phone number, so it stays. The `+` must not be after a letter, a digit, or another `+`, because there it can be the space of a query. A later group of the number must not start a card number. So the card numbers in `name=Ana+378282246310005` and in `+52 4222222222222` become `[Filtered]`.
5. **Secrets in text.** In a string, these values become `[Filtered]`:
   - The password in the user info of a URL: `postgres://app:hunter2@db/app` becomes `postgres://app:[Filtered]@db/app`. If the user is an email address, or if there is no password, the full login becomes `[Filtered]`. The password goes to the last `@` before the host, so it can have an `@`, a `/`, a `?`, or a `#`. The same rule applies to a URL that is percent-encoded one or two times.
   - The password before a host with no scheme: `app:hunter2@db.example.com:5432` becomes `app:[Filtered]@db.example.com:5432`. The password can also have the characters `@ , ; = & ? # ( ) / [ ] { } < >`, a quote, and a backslash, but not `:`. An address in a path or in brackets stays, for example `localhost:80/users/ana@example.com` and `to:<ana@example.com>`. An address after a label stays, for example `to:ana@example.com`. If the text after the label has uppercase letters, lowercase letters, and digits, it is a password.
   - The path of a webhook. A person who has the path can send messages. The host stays, for example `https://hooks.slack.com/services/[Filtered]`. The rule knows Slack, Discord, Make, Zapier, Telegram, and the old connectors of Microsoft Teams.
   - The secret parameter of a webhook: `sig` of a Teams workflow, and `key` and `token` of Google Chat. The rule knows the host of the webhook. It also applies when `&` is `\u0026` in JSON text, and when the URL is percent-encoded one or two times.
   - The token of a Telegram bot: 8 to 12 digits, `:AA`, and 33 characters.
   - A Mothtrap key: `mts_`, `mtp_`, `rbs_` or `rbp_` and 32 hex characters.
   - A known form of a token: `AKIA…`, `ASIA…`, `sk_live_…`, `sk_test_…`, `rk_live_…`, `rk_test_…`, `whsec_…`, `ghp_…` and the other `gh?_` forms, `github_pat_…`, `glpat-…`, `xox?-…`, `xapp-…`, `sk-…`, `AIza…`, and the `base64:…` key of a Laravel app.
   - The body of a private key between `-----BEGIN … PRIVATE KEY-----` and `-----END`. An encrypted key and a PGP key have lines such as `DEK-Info:` before the body. If there is no END line, for example because a size limit cut the text, the text from the start line to the end becomes `[Filtered]`. This also applies when each line of the key has other text before it, for example the time of a log. A text about the start line stays.
   - A JSON Web Token: `eyJ…`, a dot, `eyJ…`, a dot, and the signature.
   - A token after `Bearer` with 8 or more characters and at least one digit or symbol. `Bearer authentication` stays. The value after `Basic` when it decodes to `user:password`.
   - A bcrypt hash (`$2y$10$…`) and an Argon2 hash (`$argon2id$…`).
   - The value of a sensitive key in a text. The next list gives the forms.
   - An email address, also with `%40` or `%2540` in place of `@`, only when `projects.hide_emails` is true (see "Email addresses").

   The forms of a key with a value in a text are:
   - `key=value`, `key: 'value'`, `"key": "value"`, `'key' => 'value'`, `Key (key)=(value)`, `--key value`, and `<key>value</key>`. Only the value changes: `password=x` becomes `password=[Filtered]`. If the text ends before the closing quote, the scrubber filters the value up to the end of the text.
   - `key: value` with no quotes is often prose. The scrubber filters the value only when the key ends with a word such as `password`, `secret`, `token`, or `api_key`, and the value has 6 or more characters with a letter and a digit. After `token`, the value must have 16 or more characters. So `Invalid token: expired` stays. The name can have a path or an `@` before it: `/prod/db/password: hunter2`. With no space after the `:`, such a name is a host, so the port in `http://my-secret:8200/v1` stays.
   - A password with an `@` after its key. The password can have the characters `: / , = & #`, so it goes to the last `@` before white space. The host stays: `passwd: a,b=c@db.test` becomes `passwd: [Filtered]@db.test`. If the text after the `@` is not a host with lowercase letters, it is a part of the password. In a query, a form, and a URL, the host is also filtered. So `password=abc,user=ana@example.com` loses the name of the user.
   - `Authorization: value`, `Cookie: value`, `Set-Cookie: value`, and `X-Api-Key: value`, when the value has a digit or 16 or more characters.
   - The value of a key that is not sensitive. So `url='https://a.test/?token=x'` becomes `url='https://a.test/?token=[Filtered]'`.
   - JSON in a text, and JSON in a string of that JSON. The scrubber gives it the same result as an object. It reads 4 levels of JSON in a string of JSON. A deeper string with quotes becomes `[Filtered]`.
   - The rest of a text that takes too much work. The searches of a rule can read a text 16 times. A usual text needs 5 or fewer. After the limit, the scrubber puts `[Filtered]` in place of the text that it did not check.
   - A symbol before the key, for example `$pin = '4821'`.

   When a value has no clear end, the scrubber filters more and not less. For example, the first quote in `password=\"secret="x"` has no end, so the scrubber also filters `x`.

   These values stay when they have no quotes: `?`, `$1`, `:name`, `%s`, `{name}`, `none`, `null`, `nil`, `undefined`, `true`, `false`, and only digits after `tokens`. A `$` has 1 or 2 digits after it, and the name after `:` has only lowercase letters and `_`. So `password=$123456` and `password=:s3cret` do not stay. `clave` is a usual word, so `clave: 5` in a text also stays.
6. **URLs.** In `request.url`, `breadcrumbs[].data.url`, and the `Referer` and `Origin` headers, the password of the user info becomes `[Filtered]`. A path part becomes `[Filtered]` when it looks like a token: 32 or more characters of `A-Z`, `a-z`, `0-9`, `_`, and `-`, at least one digit, three or fewer `_` and `-`, and not a UUID. Rules 4 and 5 apply to the other path parts. For example, `https://shop.example.com/reset/a1b2c3d4e5f6a7b8c9d0e1f2a3b4c5d6e7f8` becomes `https://shop.example.com/reset/[Filtered]`.

   The template of the route gives a name to a path part of `request.url`. The template is `transaction`, for example `GET /password/reset/{token}`. If rule 3 matches the name, the path part becomes `[Filtered]`, also when it is short. If the name is `hash`, `sha`, `sha1`, `sha256`, `md5`, `checksum`, `digest`, `etag`, `commit`, `revision`, `slug`, or `filename`, a long path part stays. The forms `{name}`, `{name?}`, `:name`, and `<int:name>` are templates.

   Under `{session}` and `{key}`, a value of digits only is the id of a record, so it stays. The same is true for `{pin}` after the path part `pins`, for example `/pins/{pin}`. Under `{key}`, a name with words also stays, for example `site_name` or `blue-mug`.

   A fragment with a path or with parameters gets the same rules, for example `#access_token=x` and `#/reset?token=x`.

`tests/fixtures/scrub/filter-cases.json` has the cases of these rules. The next versions of the Mothtrap SDKs must obey the same cases. An older SDK filters more names and addresses before it sends an event. Each case has a place, an input, and the expected output. `tests/fixtures/scrub/keys.json` is the table of keys of rule 3 in a request. The SDKs also have rules for the fields of the user, because the app decides to send these fields. The server keeps these fields. An SDK does not filter the path of a webhook or the token of a bot. So the server applies its rules to each event. An app can also use its own client.

### Email addresses

An email address tells who has the error, so it stays by default. `projects.hide_emails` is the switch **Hide email addresses** in **Advanced** on the settings page of the project. The default is false. An owner or an admin can also change it with `PATCH /api/v1/projects/{project}`.

If the switch is on, each email address in the places of rule 5 becomes `[Filtered]`. The switch also applies to these names:

- The names of the keys, at all depths, and the names of the parameters of a query. If two keys become equal, the second key becomes `[Filtered] 2`, so no value goes away.
- `transaction`, `logger`, `server_name`, the type of an exception, and the `category` of a breadcrumb.

`user.email` and the tags keep the address, because the search and the issue filters need them. The switch applies to new events only. The switch has no effect when `projects.scrub_defaults` is false.

An address in the login of a URL is a credential, so it does not stay with the switch on or off.

The switch does not read `release`, `environment`, `fingerprint`, the source lines, and the names of files and functions.

### The text of the hash

The message can be a part of the hash of an issue. For the hash, the scrubber makes a second copy of the message with the rules of v0.10.0. The event does not have this copy, and the database does not get it. Thus a change of the PII rules does not move an error to a new issue, and one message with many email addresses is one issue. The rules of this copy never change. If the switch filters an address in the type of an exception, the hash uses the type that the app sent. `tests/fixtures/grouping/scrubbed.jsonl` has events with the hashes that v0.10.0 made. If its test fails, correct the rule and not the file.

### Allowed keys

`projects.scrub_allow` is a list of key names that rule 3 does not filter. An owner or an admin changes it on the settings page of the project (**Allowed keys**). The comparison uses the full name. It ignores the case, `-`, `_`, and spaces, so `session_kind` also allows `Session-Kind` and `sessionKind`, and it does not allow `session_kind_id`.

- The allowed name applies everywhere: the data, the URLs, and the text of an event.
- Rules 4 and 5 still apply to the value of an allowed key. So a card number and a known token do not stay.
- Rules 1 and 2 still apply to the headers and the cookies.
- A key word of `projects.scrub_rules` wins over the list.

CAUTION: Do not allow `code`, `key`, or `token`. In the query and the body, these names have one-time codes and tokens.

### The data of the user

The app gives `user.data` on purpose. Thus personal data in it stays, for example a phone number, a second email address, an address and a plan.

These rules apply to `user.data`:

- Rule 3, for the value of a key such as `password`, `token`, `api_key`, `cookie`, `pin`, `otp`, `sms_code`, or `verification_code`.
- Rule 4, for a card number in a string.
- Rule 5, for a secret in a string, for example the login of a URL.
- The words of the project (`projects.scrub_rules`).
- The switch **Hide email addresses**.

These rules do not find each secret. These values stay:

- A card number as a JSON number, for example `{"card": 4111111111111111}`.
- The value of a key with the name `code`, `key`, or `reset_code`. In a string, `code=483920` becomes `[Filtered]`.
- A reset token in the path of a URL, because rule 6 does not read `user.data`.
- A card number of at most 15 digits that rule 4 reads as a phone number, for example `card=+378282246310005`.

A phone number without `+` that passes the card check becomes `[Filtered]`. Rule 3 also has the names `ssn` and `clabe`, so their values become `[Filtered]`. `projects.scrub_allow` can allow each of the two names. Rules 4 and 5 still apply to an allowed value. So an allowed `clabe` that passes the card check is still filtered.

`user.id`, `user.email`, `user.username`, `user.name` and `user.ip_address` stay. The project words do not change them.

### Where the rules apply

The scrubber applies rule 3 to the keys in these places, at all depths: `request.headers`, `request.data`, `request.env`, the parameters of `request.query_string`, the query parameters of `request.url`, `extra`, `contexts`, `tags`, frame `vars`, breadcrumb `data`, `user.data`, `mechanism.data`, and the objects in `message.params`.

Some fields of the known contexts are not strings: `contexts.device.simulator` (a boolean) and `contexts.trace.data` (an object). These fields cannot hold `[Filtered]`. When the key of one of these fields matches rule 3 or a project word, the scrubber removes the field. In `request.query_string` and in `request.url`, the value becomes `key=[Filtered]` with no percent-encoding. A percent-encoded value that has a secret of rule 5 after the decode also becomes `[Filtered]`, for example the login of a URL.

Breadcrumbs also carry URLs. The fetch and xhr breadcrumbs of the browser SDKs and the http breadcrumbs of the server SDKs keep the query string in `data.url`. The scrubber applies the rules of `request.url` to `breadcrumbs[].data.url`. It applies the rules of `request.query_string` to `breadcrumbs[].data["http.query"]`. For example, `https://api.example.com/me?access_token=abc&page=2` becomes `https://api.example.com/me?access_token=[Filtered]&page=2`.

When `request.data` is a string, the scrubber reads it first:

- A JSON object or array: the scrubber applies rules 3, 5, and 4 to the parsed value. It also applies rules 5 and 4 to the keys, and rule 4 to the numbers. If two keys become equal, the second key gets a number. Then it writes the value back as a string.
- Text that starts with `{` or `[` but is not valid JSON, for example a body that the SDK cut: each `"key": value` with a sensitive key becomes `"key": "[Filtered]"`. The value can be a string, an object, an array, or a scalar. Then rules 5 and 4 apply.
- A form body: the request has `Content-Type: application/x-www-form-urlencoded`, or the string is `key=value` pairs joined by `&`. The scrubber applies the rules of `request.query_string`. For example, `email=ana%40example.com&password=x&page=2` becomes `email=ana%40example.com&password=[Filtered]&page=2`.
- Other text: rules 5 and 4 apply.

The normalization keeps the full string of `request.data`, so that the scrubber reads the full body. After the scrubber, the string is cut to 1,024 characters, also when the project has no PII rules.

The scrubber applies rules 5 and 4 to the strings in the same places, and to `message.formatted`, `message.message`, the strings in `message.params`, `exception.values[].value`, `exception.values[].mechanism.description`, and `breadcrumbs[].message`. So a password in an exception message becomes `[Filtered]`. The other string fields in these places, such as `extra.log_message` and `extra.notes`, get the same rules. Rules 4 and 5 do not apply to numbers outside `request.data`.

The key rules apply only in the places of the list above. The scrubber does not read the other fields of an exception, a frame, or a breadcrumb, for example `mechanism.type` and `mechanism.handled`, the file names, the function names, and the source lines. The dashboard reads `data.method`, `data.url`, `data.status_code`, `data.from`, and `data.to` of a breadcrumb, and `code.function` of `contexts.trace.data`. No key rule matches these keys.

The scrubber fails closed. If the scrubbed event does not match the model, the worker drops the event. The worker never stores the event without the PII rules.

If the switch **Hide email addresses** is off, the default rules do not change `transaction` or the fields of `user` other than `user.data`. This is a decision: the grouping, the search, the issue filters, and `users_seen` need these values. If an app puts a secret in the transaction name, the app must remove it before it sends the event.

The rules apply to `tags`, because a tag can have a secret. A tag such as `api_key` becomes `[Filtered]`, and a tag such as `code` or `customer_email` stays. The PII rules of the project (`projects.scrub_rules`) add to the default rules. The scrubber compares the project words with the same normal form of the key.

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
| `tags` | 200 tags | The worker keeps the first 200 and the tags that the server reads. `contexts.mothtrap.tags_omitted` has the number of the others. |
| A tag key | 64 characters | The worker drops the tag. |
| A tag value | 200 characters | Cut. |
| `release` | 200 characters | Cut. |
| `environment` | 64 characters | Cut. |
| `transaction` | 200 characters | Cut. |
| `platform` | 32 characters | Cut. |
| `user.id` | 128 characters | Cut. |
| The free data of the event | 50,000 values | The worker keeps the first items of each list and object. See "The values of a very large event". |
| The depth of a free-form value | 5 levels | A deeper value becomes the string `[Truncated]`. |
| A string in a free-form value | 1,024 characters | Cut. |

A cut string ends with `...`. Its full length is the limit. The other string limits are in the JSON Schema (`maxLength`).

### The values of a very large event

An event of 1 MiB can have hundreds of thousands of values, for example a list of 500,000 numbers. One value costs much more memory and time than its bytes. So an event has at most 50,000 values of free data (`ingest_core::values::MAX_VALUES`). The free data is the data under these keys: `extra`, `contexts`, `user`, `request`, `tags`, `modules`, `vars`, `data`, `params`, `fingerprint`, `sdk` and `debug_meta`. The exceptions, the frames with their source lines and the breadcrumbs do not count, because the limits above apply to them.

If the free data has more values, each list and object keeps its first items. The first of these numbers that makes the free data fit applies to all of them: 10,000, 1,000, 250, 100, 30, 10, 3, 1 and 0. A list that lost items ends with the text `<count> more items are not shown`. An object has that text in the key `[not shown]`. In `contexts`, the note is a context with that name.

The worker applies the limit after the other limits of this section and before the PII rules:

- `contexts.mothtrap.values_omitted` has the number of values that the event lost.
- The `fingerprint`, the messages, the exceptions and the frames do not change, so the event stays in its issue. The variables of a frame are free data.
- An event keeps 100 contexts or more, because the server reads some of them.
- An object keeps the keys that the PII rules or the server need to read the other keys: `state`, `grant_type`, `redirect_uri`, `code_verifier` and `User-Agent`. With the number 0, it keeps none of them, because it has no other key.
- The headers of the request always keep `Content-Type`, also with the number 0. The PII rules read it to know the format of a body that is a string.
- Some PII rules must look at the items of a list or an object to know that it is a secret, for example under the key `password_error`. If such a list or object lost items, it becomes `[Filtered]`. This also applies when a value in the object lost items.

An event from before this limit has all its values in the database. A read of it applies the same limit and does not change the stored event. A read is the issue page, the REST API, the MCP servers and the tickets. `omitted_values` in the REST API and the MCP servers has the number of values that the event lost in the worker and in the read. The issue page shows a note with that number.

An event from before the limit of 200 tags can have thousands of tags. A read shows the first 200 of them, with the same text for the others.

### Event too large

The HTTP handler refuses a raw event of more than 1 MiB. After normalization, the event JSON can still be larger than 1 MiB. In that case, the worker removes these items in this order. It stops when the JSON is 1 MiB or smaller.

1. The `vars` of all frames.
2. `raw_stacktrace` of the event and of each exception.
3. `request.data`.
4. `extra`.
5. All breadcrumbs except the newest 10.
6. `pre_context` and `post_context` of all frames.
7. All contexts except `os`, `runtime`, `browser`, `device`, `trace`, and `mothtrap`.

If the JSON is still larger than 1 MiB, the worker drops the event and logs a warning.

## Fixtures

`tests/fixtures/events/` has one normalized event for each case:

| File | Case |
|---|---|
| `laravel-queue-job.json` | sentry-laravel: an exception in a queue job, with the job in `contexts.trace` and in a breadcrumb. |
| `js-browser-breadcrumbs.json` | @sentry/browser: an uncaught error with navigation, fetch, console, and click breadcrumbs. |
| `python-chained-exception.json` | sentry-python (Django): a chained exception with `vars`. |
| `node-unhandled-rejection.json` | @sentry/node: an unhandled rejection with a custom fingerprint. |
| `message-only.json` | A Sentry client on `/store/`: a message with a template and parameters. |
| `rollbar-trace-chain.json` | pyrollbar: a `trace_chain` item. |
| `rollbar-js-trace-telemetry.json` | rollbar.js: a `trace` item with telemetry. |
| `rollbar-message.json` | rollbar-php: a `message` item. |
| `pii-scrubbed.json` | A sentry-laravel event after the default PII rules. |
| `rustybar-*.json` | The events of the golden batches of the protocol v1. `tests/fixtures/raw/pairs-v1.json` names the batch of each event. |

The events of the Sentry and Rollbar SDKs are stored events of v0.8.0 and older. They stay for two reasons. They show that the dashboard reads old events. They also hold the golden grouping table (`crates/ingest-core/tests/grouping_golden.rs`). v0.9.0 removed the raw Sentry and Rollbar input and its golden pairs, because the ingest does not read this input any more.

`tests/fixtures/raw/` has the raw batches of the protocol v1 (`rustybar-*.json`). `tests/fixtures/raw/pairs-v1.json` names the normalized events that each batch must produce, in the order of the batch. It also gives the `received_at` value and the IP address of the HTTP client. The default PII rules are on.

`tests/fixtures/payload/` has the same event, encoded by the PHP app of v0.2.0 (`message-only.v0.2.0.json.gz`) and by Rust (`message-only.rust.json.gz`). The Rust tests decode both files, so the payloads that v0.2.0 wrote stay readable.

### Use the golden pairs in an ingest test

1. Read `tests/fixtures/raw/pairs-v1.json`.
2. For each pair, send the raw batch to `POST /api/ingest/v1/batch`.
3. Set the server time to `received_at` and the client IP to `client_ip`.
4. Normalize and scrub each event item.
5. Compare each result with its expected file as JSON values, not as text.

## Change the model

1. Change this document.
2. Change `docs/event-model.schema.json`.
3. Change the structs in `crates/ingest-core/src/model.rs`.
4. Add the field to at least one fixture in `tests/fixtures/events/`.
5. If the change touches a golden pair, change the expected file.
6. Run `cargo test --workspace`.

If the codec changes, run `cargo test --lib -- --ignored write_the_rust_golden_payload` at the repo root. This test writes `message-only.rust.json.gz` again.
