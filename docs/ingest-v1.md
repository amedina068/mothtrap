<!--
This page is a copy. Do not change the text between the start marker and the end marker.
Source: https://github.com/amedina068/mothtrap-protocol, tag protocol-v1.4.0, file protocol/PROTOCOL.md.
To change the protocol, change the protocol repo and make a new tag. Then copy the file again between the markers.
Then change the tag in this page and the SHA-256 value in crates/ingest-core/tests/protocol_v1.rs.
-->

> **Source.** This page is a copy of [`protocol/PROTOCOL.md`](https://github.com/amedina068/mothtrap-protocol/blob/protocol-v1.4.0/protocol/PROTOCOL.md) of the repo `amedina068/mothtrap-protocol` at the tag `protocol-v1.4.0` (protocol 1.4). The protocol repo is the source of truth. The section [The facts of this server](#the-facts-of-this-server) at the end is not part of the copy. It gives the limits of this server and one anchor for each error code.

<!-- protocol/PROTOCOL.md at protocol-v1.4.0: start -->
# The Mothtrap ingest protocol, version 1

The source of this text is `protocol/PROTOCOL.md` in the repo [`amedina068/mothtrap-protocol`](https://github.com/amedina068/mothtrap-protocol). The server repo [`amedina068/mothtrap`](https://github.com/amedina068/mothtrap) has a copy of it in `docs/ingest-v1.md`. The paths `src/`, `crates/`, `tests/` and `docs/` in this text are paths of the server repo.

This file describes protocol 1.4. Mothtrap server v0.5.0 is the first server with protocol 1.1. Server v0.6.0 is the first server with protocol 1.2. Server v0.9.0 is the first server with protocol 1.3. Server v0.12.0 is the first server with protocol 1.4.

## Changes in 1.4

Protocol 1.4 adds the optional event field `debug_meta` (section 10, "`debug_meta`"). It gives the debug id of each JavaScript file in the stack of the event. The server finds the source map of a file with this id, so the event and the map need no release.

- The names are the names of the model of the server (`docs/event-model.md`).
- A server of protocol 1.3 or older drops the field (section 15). Then it finds the maps by release, as before. Thus an SDK can send the field to each server.
- The schema has the field in `event` (section 11).
- The planned item types move one minor version: `check_in` is 1.5 and `feedback` is 1.6.

## Changes in 1.3

Protocol 1.3 adds four optional fields to `exceptions[].mechanism`: `source`, `exception_id`, `parent_id` and `is_exception_group`. With them, an event tells the kind of each link between two exceptions, and holds an exception group as a tree (section 10, "Linked exceptions and exception groups").

- `source` is the attribute of the parent exception that holds the exception. For example: `__cause__` or `__context__` in Python, `cause` in JavaScript, and `exceptions[0]` for a member of a group.
- `exception_id` and `parent_id` make the list a tree. A list with no ids is a chain, as in protocol 1.2.
- `is_exception_group` is true for an `ExceptionGroup` in Python and for an `AggregateError` in JavaScript.
- A server of protocol 1.2 or older drops the four fields (section 15) and reads the list as a chain. Thus an SDK can send the fields to each server.
- The schema has the four fields in `exception.mechanism` (section 11).
- The planned item types move one minor version: `check_in` is 1.4 and `feedback` is 1.5. Protocol 1.4 moves them again (see "Changes in 1.4").

The fields are a protocol change, not a convention in `mechanism.data`, for these reasons:

- The server model keeps `source`, `exception_id` and `parent_id` as typed fields of the mechanism (`docs/event-model.md`). A key in the free object `mechanism.data` does not go into these fields.
- The schema can check a field. It cannot check a key in a free object.
- Each SDK sends the same names.

## Changes in 1.2

Protocol 1.2 adds the item type `deploy` (section 12). A deploy tells the server that a release went to an environment, and which commit it holds.

- Only a server key can send a deploy. A browser key gets the item code `item_type_not_allowed`.
- Each deploy has a client id. The server keeps one deploy for each `(project_id, client id)` (section 8).
- A deploy with a commit gives the commit of its release. The commit of an event comes from its release only: first the commit of a deploy, then a SHA in the release name. Protocol 1.2 adds no event field.
- A server of protocol 1.1 answers `unsupported_item_type` for a deploy, with a `Mothtrap-Rate-Limits` entry with the reason `unsupported`. An SDK reads `Mothtrap-Protocol` and sends a deploy only to a server of protocol 1.2 or later (section 15).
- The schema has the new definition `deploy` (section 11). `invalid_item` also covers a deploy that breaks a rule of section 12.

## Changes in 1.1

Protocol 1.1 changes the product name from rustybar to Mothtrap. The meaning of each field, code and header stays the same.

| Item | Name in 1.0 | Name in 1.1 |
|---|---|---|
| Server key prefix | `rbs_` | `mts_` |
| Browser key prefix | `rbp_` | `mtp_` |
| Protocol header | `Rustybar-Protocol` | `Mothtrap-Protocol` |
| Rate limit header | `Rustybar-Rate-Limits` | `Mothtrap-Rate-Limits` |
| Server context | `contexts.rustybar` | `contexts.mothtrap` |
| SDK name | `rustybar.<language>` | `mothtrap.<language>` |
| Env names | `RUSTYBAR_*` | `MOTHTRAP_*` |

The old names stay valid until server v1.0.0. These rules apply until then:

- The server accepts a key with the prefix `mts_`, `mtp_`, `rbs_` or `rbp_`. A key that exists keeps its prefix. A new key or a rotated key gets `mts_` or `mtp_`.
- The server accepts a request with `Mothtrap-Protocol` or with `Rustybar-Protocol`.
- Each answer has `Mothtrap-Protocol` and `Rustybar-Protocol` with the same value. An answer with `Mothtrap-Rate-Limits` also has `Rustybar-Rate-Limits` with the same value. The CORS answers allow and expose both names.
- An SDK sends `Mothtrap-Protocol`. In an answer, it reads the new name first. If the answer has only the old name, the SDK reads the old name. A server older than v0.5.0 sends only the old names.
- New events get `contexts.mothtrap`. Events that the server stored before v0.5.0 keep `contexts.rustybar`. Both contexts belong to the server. The server drops both when an SDK sends them.
- `sdk.name` can start with `mothtrap.` or with `rustybar.`. An SDK of protocol 1.1 sends `mothtrap.`.
- An SDK reads the `MOTHTRAP_*` env names first. It reads the `RUSTYBAR_*` env names as a fallback. For example, it reads `MOTHTRAP_URL` first, then `RUSTYBAR_URL`.
- The later item types move one minor version: `deploy` is 1.2, `check_in` is 1.3 and `feedback` is 1.4. Protocol 1.3 moves `check_in` and `feedback` again (see "Changes in 1.3").

A server older than v0.5.0 does not allow the header `Mothtrap-Protocol` in its CORS preflight answer. A browser SDK that sends this header to such a server gets no answer. The default browser form (section 4) sends no custom header, so it works with each server.

## Contents

1. Goals and rules
2. Transport
3. Authentication and keys
4. CORS for browsers
5. The batch request
6. Responses and error codes
7. Rate limits and retries
8. Idempotency
9. Size limits
10. The event item, version 1
11. The JSON Schema
12. Other item types
13. The map to the internal event model
14. Grouping
15. Versioning and compatibility
16. Sources that we studied

---

## 1. Goals and rules

The protocol has these goals:

- A Mothtrap outage never affects the app, and an SDK adds no latency to the app. A lost event is acceptable. A slow or broken app is not (section 7).
- One endpoint, one JSON body shape, one key header.
- The server has its own event model (`docs/event-model.md`), its grouping and its tables. The protocol does not change them (section 13).
- The server is liberal and the SDK is strict. The server accepts a missing optional field and fills a default. An SDK must send every field that this file marks "SDK must send".
- A key never goes into the body. The server checks the key before it reads the body.

These words have one meaning in this file:

| Word | Meaning |
|---|---|
| batch | One HTTP request body. It holds 1 to 100 items. |
| item | One unit in a batch: an event or a deploy, and later a check-in or a feedback. |
| event | One error or one log message that an app captured. |
| key | A project key of kind `rustybar` (section 3). It has the scope `server` or `browser`. |
| SDK | A client library that sends batches, for example `mothtrap/mothtrap-laravel`. |
| app path | Code that holds a request, a job, a command or an event loop of the app. In PHP, each send of the SDK is on the app path, also in a queue worker. |
| background sender | Code that sends and does not hold the app. For example: `fetch` in a browser or in Node.js, the worker thread in Python, or a local agent process that gets the events of a PHP app. |
| outage pause | The time after a failed send in which the SDK opens no connection (section 7). |
| model | The normalized event that the worker writes into `events.payload`. |

---

## 2. Transport

| Property | Value |
|---|---|
| Method | `POST`. The browser preflight uses `OPTIONS`. |
| Path | `/api/ingest/v1/batch`. The server also accepts `/api/ingest/v1/batch/`. |
| Scheme | HTTPS. A server SDK can use HTTP for an internal host only (see "The scheme" below). |
| Body | One JSON object, UTF-8 (section 5). |
| `Content-Type` | `application/json`. A browser can send `text/plain;charset=UTF-8` (section 4). Other types get `415`. |
| `Content-Encoding` | None, `gzip` or `zstd`. |
| Protocol header | `Mothtrap-Protocol: 1.4` (the minor version that the SDK speaks). Until server v1.0.0, the server also accepts `Rustybar-Protocol`. |
| `User-Agent` | `<sdk name>/<sdk version>`, for example `mothtrap.php.laravel/1.0.0`. A browser keeps its own `User-Agent`. |

The path has no project id. The key tells the server the project.

The REST API is under `/api/v1`. The ingest path is in the ingest route group, so it has no session, no CSRF and no Inertia.

### The scheme

An SDK sends the key in each request. On plain HTTP, each network hop between the app and the server can read the key. Thus an SDK uses HTTPS for a public host.

A server SDK can use HTTP for an internal host. An app in Docker often reaches the server by a service name on a private network, with no TLS. These hosts are internal:

- `localhost`, and a name that ends in `.localhost`, `.test`, `.internal` or `.local`.
- A name with no dot, for example `mothtrap`. Docker Compose gives each service a name of this form.
- A loopback or private IPv4 address: `127.0.0.0/8`, `10.0.0.0/8`, `172.16.0.0/12` and `192.168.0.0/16`.
- The IPv6 loopback `::1`, and a unique local IPv6 address (`fc00::/7`).

All other hosts need HTTPS. Link-local addresses (`169.254.0.0/16` and `fe80::/10`) are not internal hosts, because cloud metadata services use them. An SDK reads the host from the URL text only. It does not use DNS for this check. If the URL breaks these rules, the SDK logs one error and sends nothing.

A browser SDK uses the URL that the app gives it. This rule does not apply to browser SDKs.

### Compression

The decoder of the server (`src/ingest/http/body.rs`) also reads `deflate`, `br` and a list such as `gzip, br`. The contract of v1 names only `gzip` and `zstd`. An SDK must use only these two.

- A server SDK compresses a body larger than 1 KiB with `gzip`. `zstd` is an option when the runtime has it.
- A browser SDK does not compress by default, because the header `Content-Encoding` makes a preflight. A browser SDK can compress with `CompressionStream("gzip")` when the app turns it on.

### Batching

An SDK collects items and sends them together. These values are the defaults:

| SDK type | Send the batch when |
|---|---|
| A PHP request (PHP-FPM) | The request ends. The SDK sends after the response, in the `terminate` phase. |
| A queue worker or a long command (PHP, Node, Python) | 50 items, or 1 MiB of JSON, or 5 seconds since the first item, or the end of a job. |
| A browser page | 20 items, or 5 seconds, or the `pagehide` event. |

A long-running server SDK can send the first item after a quiet time early, for example after 100 ms. A quiet time is 5 seconds or more with no send. The items that follow use the values of the table. Thus a stop of the process loses fewer items, and a burst makes only one more request.

On `pagehide`, a browser SDK uses `fetch` with `keepalive: true`. The browser limits all keepalive bodies of a page to 64 KiB. Thus the SDK sends at most 60 KiB on `pagehide` and drops the oldest items over that size.

### The queue bound

A long-running SDK (a queue worker, a browser page, Node.js, Python) keeps the items that wait for a send in a queue in memory. A slow server or a loop of errors in the app must not use all the memory of the app. Thus the queue has a bound:

- The queue has a limit by count and a limit by bytes.
- The limits count each item that the SDK did not send, each item of a request that has no answer yet, and each item that waits for a retry.
- The app can change the limits with options. The README of each SDK gives the defaults.
- When the queue is full, the SDK drops the new item. It never waits. It counts the dropped items, as for a rate limit (section 7).
- A full queue never throws into the app and never blocks the code of the app. The SDK does not log one error for each dropped item.

The contract scenario `queue_overflow` tests these rules.

### The end of a process

A server SDK installs a handler for an exception that no code catches. In Node.js, it also installs a handler for a promise rejection that no code handles. The handler does these steps:

1. It captures the error as an event with `mechanism.handled` false. The `mechanism.type` is `onuncaughtexception` or `onunhandledrejection` in Node.js, and `excepthook` in Python.
2. It sends the queue. It waits 2 seconds at most, and 0 seconds during an outage pause (section 7).
3. It keeps the behavior of the runtime. If the runtime ends the process, the process ends with the exit code of the runtime, for example 1 in Node.js and in Python. If the app has its own handler that keeps the process alive, the SDK does not end the process.

The time limit of step 2 applies to each end of a process, also to an end with no error.

The contract scenarios `uncaught_exit_flush` and `unhandled_rejection` test these steps.

---

## 3. Authentication and keys

### The key header

| Key scope | Where the key goes |
|---|---|
| `server` | `Authorization: Bearer <key>`. Nowhere else. |
| `browser` | `Authorization: Bearer <key>`, or the query parameter `?key=<key>`. |

A server key in the query gets `403` with the code `key_in_query`. The reason: a query string goes into access logs and proxy logs, and a server key is a secret.

The browser key can go into the query. Then a browser can send with no preflight (section 4). A browser key is public by design. It is in the JavaScript bundle of the app.

### The key format

A key is a prefix plus 32 lowercase hex characters (128 random bits):

| Scope | Prefix | Example |
|---|---|---|
| `server` | `mts_` | `mts_4f1c0e9a7b2d4c6e8a0b1c2d3e4f5a6b` |
| `browser` | `mtp_` | `mtp_9e8d7c6b5a4f3e2d1c0b9a8f7e6d5c4b` |

The prefix tells a person, a log scrubber and a secret scanner what the key is.

The keys of protocol 1.0 have the prefixes `rbs_` (server) and `rbp_` (browser). These keys stay valid until server v1.0.0. A key keeps its prefix. A new key or a rotated key gets `mts_` or `mtp_`.

A key that does not match `^(mt|rb)[sp]_[0-9a-f]{32}$` gets `401` with the code `malformed_key`. The server does not look up such a key.

### What each scope can do

| Action | `server` | `browser` |
|---|---|---|
| Send `event` items | yes | yes |
| Send `feedback` items (protocol 1.6) | yes | yes |
| Send `deploy` items (protocol 1.2) | yes | no |
| Send `check_in` items (protocol 1.5) | yes | no |
| Send from a page in a browser (the request has an `Origin` header) | no, `403 server_key_in_browser` | yes |
| Ask the server to fill `user.ip_address` from the client address | yes | yes |
| Key in the query string | no | yes |

The `Origin` rule finds a server key that an app put into its front-end bundle by mistake. The server refuses the request and the dashboard shows the refusal on the Keys page. A non-browser client can forge `Origin`. Thus this rule is an aid for honest apps, not a security barrier.

A browser SDK must not send with a server key. If the key starts with `mts_` or `rbs_`, the SDK turns itself off before the first request and logs one error. Thus the secret key does not go into the query string, the access logs or the proxy logs.

### The map to `project_keys`

The table `project_keys` (`docs/schema.md`) holds the keys. A key of protocol v1 has this `kind` and `scope`:

| `kind` | `scope` | Opens | Since |
|---|---|---|---|
| `rustybar` | `server` | `/api/ingest/v1/batch` | v0.4.0 |
| `rustybar` | `browser` | `/api/ingest/v1/batch` | v0.4.0 |

The value `rustybar` of `kind` keeps the name of protocol 1.0, because the stored keys have it. A key of another `kind` opens no route.

Rules:

- For a browser key, `public_key` has the full key with its prefix (36 characters). For a server key, `public_key` has only a digest of the key. The column is `varchar(64)` and unique.
- `docs/schema.md` gives the meaning of `is_active`, `rate_limit_per_minute` and `last_used_at`.
- The key cache (`src/ingest/keys.rs`) finds a key by `public_key` and reads `kind` and `scope`.
- A new project gets one `server` key and one `browser` key.
- The nullable column `allowed_origins` (a JSON list) limits a browser key to the origins of the app. Section 4, "Allowed origins", gives the rules. A server key cannot have the list. Mothtrap server v0.5.0 and older versions do not have the column, so each browser key of these servers accepts each origin.

### Key checks, in order

1. The path is known. An unknown version, for example `/api/ingest/v2/batch`, gets `404 unknown_version`.
2. The failure limit of the client address (`FailureLimiter`). An address over the limit gets `429 too_many_failures`. The server reads no body.
3. The key is present (`401 missing_key`) and has the correct form (`401 malformed_key`).
4. The key exists, has `kind = rustybar` and is active (`403 invalid_key` or `403 key_disabled`). One text covers an unknown key, a rotated key and a key of another kind.
5. The key scope fits the request: `403 key_in_query` or `403 server_key_in_browser`. A browser key with a list of allowed origins needs an `Origin` header with an allowed origin: `403 origin_not_allowed` (section 4).
6. The spool has room for the project (`429 spool_full`). The server reads no body.

Steps 2 to 6 run before the server reads the body. A refusal at step 3 or 4 adds one failure to the client address (`refusal.rs`).

---

## 4. CORS for browsers

The ingest CORS middleware (`src/ingest/http/cors.rs`) gives the answers. The v1 route has its own header lists.

### Requests with no preflight

A browser sends a "simple" request with no preflight when all of these are true:

- The method is `POST`.
- `Content-Type` is `text/plain;charset=UTF-8`.
- The request has no `Authorization`, no `Content-Encoding` and no custom header.

The browser SDK uses this form by default. The key goes into `?key=`. The protocol version goes into the query too: `?key=mtp_...&protocol=1.4`. The server reads a `text/plain` body on this route as JSON.

### Preflight answers

For `OPTIONS /api/ingest/v1/batch`, the server answers `204` with these headers:

| Header | Value |
|---|---|
| `Access-Control-Allow-Origin` | `*`. When the query has a browser key with a list of allowed origins, the allowed origin of the request (see "Allowed origins"). |
| `Access-Control-Allow-Methods` | `POST, OPTIONS` |
| `Access-Control-Allow-Headers` | `authorization, content-type, content-encoding, mothtrap-protocol, rustybar-protocol` |
| `Access-Control-Max-Age` | `3600` |

Each `POST` answer has these headers:

| Header | Value |
|---|---|
| `Access-Control-Allow-Origin` | Same rule as the preflight. |
| `Access-Control-Expose-Headers` | `retry-after, ratelimit-limit, ratelimit-remaining, ratelimit-reset, mothtrap-rate-limits, mothtrap-protocol, rustybar-rate-limits, rustybar-protocol, deprecation, sunset` |

The server never sends `Access-Control-Allow-Credentials`. A browser SDK sends with `credentials: "omit"`.

### Allowed origins

A browser key is public, so each page can copy it. The owner of a project can limit a browser key to the origins of the app with the list `allowed_origins`. The code `origin_not_allowed` was in the error table of protocol 1.0, so the protocol version does not change. Mothtrap server v0.5.0 does not have the list. Server v0.6.0 adds it.

The rules of the list:

- A null or empty list allows each origin. This is the default.
- Each entry is an origin: `scheme://host` or `scheme://host:port`. An entry has no path, no query, no fragment and no trailing slash.
- The scheme is `https`. The scheme `http` is valid only for the hosts `localhost` and `127.0.0.1`.
- The server keeps each entry in lowercase and with no default port (`443` for `https`, `80` for `http`).
- An entry can use `*.` in front of the host for the subdomains of a domain: `https://*.example.com`. The `*` matches exactly one DNS label.
- After `*.`, a wildcard entry has at least two labels. Thus `*`, `https://*` and `https://*.com` are not valid. A wildcard entry uses `https`.
- A list has at most 20 entries.
- A server key cannot have a list.

For example, the entry `https://*.example.com` matches `https://shop.example.com`. It does not match `https://example.com`, `https://a.b.example.com` or `http://shop.example.com`.

The check of a `POST` with a browser key that has a list that is not empty:

1. The request must have an `Origin` header. A request with no `Origin` gets `403 origin_not_allowed`. Thus a client that is not a browser must also send `Origin` with this key.
2. The server compares the `Origin` value, in lowercase and with no default port, with each entry. The scheme, the host and the port must match. An origin that matches no entry gets `403 origin_not_allowed`.
3. The answer to an allowed origin has `Access-Control-Allow-Origin` with the origin of the request, and `Vary: Origin`.
4. The `403 origin_not_allowed` answer has `Access-Control-Allow-Origin: *`, as each other error answer. Thus a browser SDK can read the code, and does not see a network error.

The check runs at step 5 of the key checks (section 3), before the server reads the body. It does not add a failure to the client address, because the key is valid.

The check of a preflight:

- When the query of the preflight has `key` with a browser key that has a list, the server checks the `Origin` header with the same rules. An allowed origin gets `204` with `Access-Control-Allow-Origin` set to that origin, and `Vary: Origin`. Each other origin gets `403 origin_not_allowed` with no `Access-Control-Allow-Origin`. Then the browser does not send the `POST`.
- Each other preflight gets `Access-Control-Allow-Origin: *`. For example, a browser does not send `Authorization` in a preflight, so the server cannot know the key. The `POST` then gets the check.

The default browser form (no preflight, see above) always lets the SDK read `origin_not_allowed`. When a request needs a preflight and the server refuses the origin, the browser blocks the request. Then the SDK sees a network error.

A client that is not a browser can forge `Origin`. Thus the list is not a security barrier. It stops other sites that copy the key into their pages. The rate limits (section 7) stay the defense against floods.

---

## 5. The batch request

### The body

```json
{
  "sent_at": "2026-12-16T10:00:00.250Z",
  "sdk": {
    "name": "mothtrap.php.laravel",
    "version": "1.0.0",
    "integrations": ["exception_handler", "log_channel", "queue", "console"],
    "packages": [
      { "name": "composer:mothtrap/mothtrap-php", "version": "1.0.0" },
      { "name": "composer:mothtrap/mothtrap-laravel", "version": "1.0.0" }
    ]
  },
  "items": [
    {
      "type": "event",
      "id": "0f8a3c1e-6b2d-4f7a-9c1e-2d3b4a5c6d7e",
      "data": { "...": "the event, section 10" }
    }
  ]
}
```

| Field | Required | Notes |
|---|---|---|
| `sent_at` | SDK must send | RFC 3339 time when the SDK sent the request. The server uses it to correct the clock of the client (below). |
| `sdk` | SDK must send | The SDK that sent the batch. The server copies it into each event. If it is missing, the model gets `{"name": "unknown"}`. |
| `sdk.name` | yes, in `sdk` | `mothtrap.<language>[.<framework>]`, for example `mothtrap.javascript.vue`. Maximum 64 characters. The server also accepts the prefix `rustybar.` of protocol 1.0. |
| `sdk.version` | SDK must send | Semver of the SDK. |
| `sdk.integrations` | no | The names of the active integrations. |
| `sdk.packages` | no | The packages of the SDK, with `composer:`, `npm:` or `pypi:` in front of the name. |
| `items` | yes | 1 to 100 items. |
| `items[].type` | yes | `event` in protocol 1.0, and `deploy` from protocol 1.2. Section 12 lists the types. |
| `items[].id` | SDK must send | A lowercase UUID with hyphens. It is the idempotency key (section 8). For an event, it becomes `event_id`. If it is missing, the server makes a random UUID v4, and the item is not idempotent. |
| `items[].data` | yes | A JSON object. Its shape depends on `type`. |

The server drops an unknown top-level field and an unknown field of an item. Section 15 gives the reason.

### The clock correction

Some clients have a wrong clock, mostly browsers. When `sent_at` and the time of the server differ by more than 60 seconds, the worker moves each time of the event by the difference: `timestamp` and each breadcrumb `timestamp`. The worker writes the difference in seconds into `contexts.mothtrap.clock_skew_seconds`. A difference of 60 seconds or less changes nothing.

The time of the server is `received_at`, the time when the server received the request. The difference is `received_at` minus `sent_at`. The worker moves each time by the full difference, with its fraction.

`contexts.mothtrap.clock_skew_seconds` is an integer. It is the difference in whole seconds, with the fraction dropped. A positive value means that the clock of the client is behind the clock of the server. A negative value means that the clock of the client is ahead. When the worker does no correction, the event has no `clock_skew_seconds`. An event that the server stored before v0.5.0 has the value in `contexts.rustybar.clock_skew_seconds`.

For example, `sent_at` is `10:03:00.300Z` and `received_at` is `10:05:00.300Z`. The difference is 120 seconds. The event `timestamp` `10:02:59.870Z` becomes `10:04:59.870Z`, and `clock_skew_seconds` is `120`.

If `sent_at` is missing or is not a valid time, the worker does no correction.

### Example with curl

```sh
curl -sS -X POST "https://errors.example.com/api/ingest/v1/batch" \
  -H "Authorization: Bearer mts_4f1c0e9a7b2d4c6e8a0b1c2d3e4f5a6b" \
  -H "Content-Type: application/json" \
  -d '{"sdk":{"name":"curl","version":"1"},"items":[{"type":"event","data":{"level":"error","message":{"formatted":"Hello from curl"}}}]}'
```

This is the smallest valid batch. The server fills `id`, `timestamp` and `platform`.

---

## 6. Responses and error codes

### Success

The server answers `202 Accepted` when the batch has a valid shape and the server accepted at least one item. The body lists each item in the order of the request:

```json
{
  "protocol": "1.4",
  "project_id": 12,
  "accepted": 1,
  "rejected": 1,
  "items": [
    { "id": "0f8a3c1e-6b2d-4f7a-9c1e-2d3b4a5c6d7e", "status": "accepted" },
    {
      "id": "1a2b3c4d-5e6f-4a7b-8c9d-0e1f2a3b4c5d",
      "status": "rejected",
      "error": {
        "code": "unsupported_item_type",
        "message": "This server does not accept the item type check_in.",
        "path": "/items/1/type"
      }
    }
  ]
}
```

- `accepted` means that the server has the item. The item is in the spool, or it is a repeat of an issue that is over its limit on the server (section 7). The server counts such a repeat and does not store its details. It can hold the count in memory for 2 seconds at most. The worker writes the items of the spool later. The worker can still drop it, for example a duplicate or an event that is larger than 1 MiB after normalization. The SDK does not see these drops. `/healthz` and the dead-letter folder show them.
- A duplicate `id` gets `accepted` again (section 8).
- `mothtrap:test` uses `project_id` to print a link to the issue.

When the shape is valid but the server accepted no item, the answer is `422` with the same body and an `error` object at the top level.

### Errors

Each error answer has this body:

```json
{
  "error": {
    "code": "invalid_key",
    "message": "The key is not valid for this endpoint. Copy the current key from the Keys page of the project.",
    "docs": "https://errors.example.com/docs/ingest/v1#invalid_key"
  }
}
```

`code` is stable within protocol v1. `message` is for people and can change. The `docs` URL uses `APP_URL` of the instance.

| Status | `code` | Cause | SDK action |
|---|---|---|---|
| `400` | `invalid_json` | The body is not JSON. | Drop the batch. Log one error. |
| `400` | `invalid_batch` | The JSON is not a batch: no `items`, `items` is not a list, an item has no `type` or no `data`. | Drop the batch. Log one error. |
| `400` | `too_many_items` | More than 100 items. | Split the batch. Send the halves. |
| `401` | `missing_key` | No key. | Turn off the client. Log one error. |
| `401` | `malformed_key` | The key does not have the key form. | Turn off the client. Log one error. |
| `403` | `invalid_key` | Unknown, rotated or of another kind. | Turn off the client. Log one error. |
| `403` | `key_disabled` | `is_active` is false. | Turn off the client. Log one error. |
| `403` | `key_in_query` | A server key in the query. | Turn off the client. Log one error. |
| `403` | `server_key_in_browser` | A server key from a browser page. | Turn off the client. Log one error. |
| `403` | `origin_not_allowed` | The browser key has a list of allowed origins, and the request has no `Origin` header or an origin that is not in the list (section 4). | Turn off the client. Log one error. Do not retry. |
| `404` | `unknown_version` | The path has a protocol version that the server does not know. | Turn off the client. Log one error. |
| `405` | `method_not_allowed` | Not `POST` or `OPTIONS`. | Turn off the client. |
| `408` | `body_timeout` | The body did not arrive in 30 seconds. | Retry or start an outage pause (section 7). |
| `413` | `body_too_large` | The body is larger than 20 MiB, before or after decompression. | If the batch has more than one item, split it and send the halves one time. Else drop it. |
| `415` | `unsupported_media_type` | `Content-Type` is not JSON or text. | Drop the batch. Log one error. |
| `415` | `unsupported_encoding` | An unknown `Content-Encoding`, or a body that does not decode. | Drop the batch. Log one error. |
| `422` | `no_item_accepted` | The shape is valid, but each item has a rejection. | Drop the batch. Do not retry. |
| `429` | `rate_limited` | The key or the project is over its limit. | Wait for `Retry-After`. |
| `429` | `spool_full` | The spool of the server or the share of the project is full. | Wait for `Retry-After`. |
| `429` | `too_many_failures` | The client address sent too many keys that are not valid. | Wait for `Retry-After`. |
| `429` | `busy` | The server holds too many bodies with no checked key. | Wait for `Retry-After`. |
| `500` | `internal_error` | A fault in the server. | Retry or start an outage pause (section 7). |
| `503` | `cannot_store` | The server cannot write to the spool. | Retry or start an outage pause (section 7). |

"Turn off the client" means: the SDK sends nothing more in this process. A PHP SDK stores the state for 10 minutes in the state store of the outage pause (section 7), so that other PHP workers stop too.

A `401`, `403`, `404` or `405` turns off the client only when the body has a Mothtrap error code: a text in `error.code` of the JSON body. A code that the SDK does not know also counts (section 15). With no code, the answer comes from a proxy or from another server. Then the SDK starts an outage pause (section 7), because a proxy can give such an answer for a short time.

A server older than v0.4.0 answers a plain `404` with no code, so it also gets an outage pause. For a `404` with no code, the log line of the pause tells the two usual causes: the URL is wrong, or the Mothtrap server is older than v0.4.0.

### Item errors

An item can get `status: "rejected"` with one of these codes. The SDK never sends a rejected item again.

| `code` | Cause |
|---|---|
| `invalid_item` | `id` is not a UUID, or `data` is not an object. For a `deploy`: a rule of section 12 is broken, for example no `release` or a `commit.sha` that is not a SHA. |
| `unsupported_item_type` | The server does not know the `type`. The answer also has a `Mothtrap-Rate-Limits` entry with the reason `unsupported` (section 7). |
| `item_type_not_allowed` | The key scope does not allow the type, for example a `deploy` with a browser key. |
| `item_too_large` | The JSON of `data` is larger than 1 MiB. |
| `rate_limited` | The batch has more items than the bucket has tokens. The server accepted the first items and refused the rest. |

The HTTP handler checks only the shape of each item. The worker does the full normalization. An event that the worker cannot normalize goes to the dead-letter folder (`src/ingest/dead_letter.rs`).

---

## 7. Rate limits and retries

### The limits

The server has a token bucket for each key and for each project, from `rate_limit_per_minute`, with the default of `MOTHTRAP_DEFAULT_RATE_LIMIT` (`RUSTYBAR_DEFAULT_RATE_LIMIT` until server v1.0.0). One item takes one token. A deploy takes one token, as an event does.

A batch can take more tokens than the bucket has. Then the server accepts the first items that fit and refuses the rest with the item code `rate_limited`. If no item fits, the answer is `429 rate_limited`. Without this partial rule, a batch of 100 items never fits a limit of 60 events each minute.

A server can also have a limit for each issue. A repeat over this limit is `accepted` and takes no token from the bucket of the key and of the project. Thus an error in a loop does not hide the other errors of the project. A repeat from a browser key always takes a token from one bucket or more. An SDK does nothing for this limit.

### The headers

Each `202`, `422` and `429` answer has these headers:

| Header | Value |
|---|---|
| `RateLimit-Limit` | The limit of the tightest bucket, in items each minute. |
| `RateLimit-Remaining` | The whole tokens that stay in that bucket. |
| `RateLimit-Reset` | The seconds until the bucket has one token. |
| `Mothtrap-Protocol` | The highest protocol version of the server, for example `1.4`. |
| `Rustybar-Protocol` | The same value as `Mothtrap-Protocol`. The server sends it until v1.0.0. |

The names are the names of the early IETF draft for rate-limit headers. Many HTTP clients read them.

Each `429` and `503` answer also has:

| Header | Value |
|---|---|
| `Retry-After` | Whole seconds. The server never sends an HTTP date. |
| `Mothtrap-Rate-Limits` | One entry or more for each item type, see below. |
| `Rustybar-Rate-Limits` | The same value as `Mothtrap-Rate-Limits`. The server sends it until v1.0.0. |

`Mothtrap-Rate-Limits` is a list of entries, separated by commas. An entry is `<seconds>:<types>:<scope>[:<reason>]`:

- `<types>` is a list of item types separated by `;`. An empty list means all types.
- `<scope>` is `key`, `project` or `server`.
- `<reason>` is `rate_limited`, `spool_full` or `unsupported`.

Examples:

```text
Mothtrap-Rate-Limits: 12::project:rate_limited
Mothtrap-Rate-Limits: 86400:check_in;feedback:server:unsupported
```

The second example tells an SDK that this server does not accept `check_in` and `feedback`. The SDK stops sending these types for one day. A `202` answer can also have this header when an item got `unsupported_item_type`. Thus a new SDK works with an old v0.4 server and does not send the same refused items again and again. A server older than v0.5.0 sends only `Rustybar-Rate-Limits`. An SDK reads `Mothtrap-Rate-Limits` first, and `Rustybar-Rate-Limits` when the answer has no `Mothtrap-Rate-Limits`.

### The retry rules for SDKs

The rules depend on the code that sends: the app path or a background sender (section 1). The app path never retries. The last column applies to the app path and to a background sender.

| Answer | A background sender retries | An outage pause starts when no retry remains |
|---|---|---|
| A network error or a timeout before the server answered | Yes | Yes |
| `408`, `500`, `502`, `503`, `504` | Yes | Yes |
| Another `5xx`, for example `522` from a proxy | No | Yes |
| `429` | Yes, after `Retry-After` | No |
| `202` with a valid Mothtrap body, `422` | No. The answer is final for each item. | No |
| A `2xx` or a `3xx` with no valid Mothtrap body, for example `200` with an HTML page | No | Yes |
| `400`, `415` | No | No |
| `401`, `403`, `404`, `405` with a Mothtrap error code | No. The SDK turns off the client (section 6). | No |
| `401`, `403`, `404`, `405` with no Mothtrap error code | No | Yes |
| `413` | Split one time, see section 6. | No |

A valid Mothtrap body of a `2xx` is a JSON object with the list `items` (section 6). The SDK does not follow a redirect.

### The limits for an answer

An outage often gives an answer from a proxy. These limits apply to each answer, also to an error answer:

- The SDK reads 64 KiB at most of the body. A larger body is not a valid Mothtrap body and has no Mothtrap error code. The SDK then closes the connection.
- The SDK ignores a `Retry-After` that is not a non-negative integer or a valid HTTP date.
- If the answer has no Mothtrap error code (section 6), the SDK uses 1 hour at most from `Retry-After`. This limit applies to each wait: before a retry, for a rate limit and for an outage pause. The entries of `Mothtrap-Rate-Limits` keep their value.

While a `Retry-After` or a `Mothtrap-Rate-Limits` entry is active, the SDK drops new items of the blocked types. It does not queue them. It counts the dropped items. A later protocol version can send these counts to the server.

### The app path

1. The SDK tries one time. It never retries and never sleeps.
2. The connect timeout is 1 second at most.
3. The total timeout is 2 seconds at most, for all the batches of one flush together.
4. The two halves of a batch that got `413` are not a retry. They use the same 2 seconds.
5. If one flush takes more than 1 second, the SDK starts an outage pause, also when the server accepts the batch. A slow probe also starts a new pause.

These rules apply to a PHP web request, a PHP queue worker and a PHP command. A PHP SDK sends on the thread of the app, so each wait of the SDK is a wait of the app.

### The background sender

A background sender tries at most 3 retries. Then it drops the batch. One request has a total timeout of 10 seconds at most, with the body of the answer included. A timeout is a failed send.

The wait before a retry:

1. If the answer has a valid `Retry-After`, the SDK waits for that time.
2. Else the SDK waits 1 second, then 2, then 4. It uses full jitter: a random wait between 0 and that value.

### The outage pause

1. When a send fails and no retry remains, the SDK starts an outage pause of 60 seconds. The table above gives the answers that start a pause.
2. When a pause starts, the SDK drops the items that wait in the queue or for a retry, and counts them. It never sends them after the pause.
3. During the pause, the SDK drops new items, counts them and opens no connection.
4. After the pause, one send is the probe. The probe is one request with no retry. If its answer starts a pause, the new pause starts at once. Else normal operation starts again.
5. If the answer has `Retry-After` or `Mothtrap-Rate-Limits`, the longer of the two waits wins. A second start of a pause never makes the active pause shorter, for example when a flush is slow and also fails.
6. The SDK writes one log line when a pause starts, not one line for each dropped item. This line never goes to a log channel that sends to Mothtrap.
7. An explicit command of a user, for example `mothtrap:test` or `mothtrap:deploy`, ignores the pause. It shows the status of the answer and the time of the request. On the app path, it shows a warning when the time is more than 1 second, because such a flush starts a pause.

The log line of a pause has this content:

- The host of the Mothtrap URL. The line never has the key.
- The cause: the HTTP status, a network error, a timeout, or the time of a slow flush.
- For a `3xx`, the host of its `Location`.
- The length of the pause.
- The fact that the SDK drops the events until the end of the pause.

In PHP, a process often lives for one request only. Thus the pause is in a state store that the processes of the app share. The default is a private folder of files, because a cache server can also be slow or down. All the processes of the same system user on one server share this folder. To share the state between users or servers, an app can select its cache store:

- One process only sends the probe. The other processes continue the pause until the result is known. If the process of the probe ends with no result, another process can send a new probe after 15 seconds. Only one process takes it over. This time is longer than each request timeout.
- If the store is down or slow, the SDK uses the memory of the process. A fault of the store never reaches the app and never adds a wait on each event.

### A fault in the SDK

A fault in the SDK never reaches the app. The SDK throws no exception into the app, changes no exit code, leaves no promise rejection with no handler, and does not capture its own errors again and again.

The contract scenarios `outage_*` and `app_path_*` test the rules of the app path and of the outage pause. The scenarios `retry_*` and `idempotent_retry` test a background sender.

---

## 8. Idempotency

- Each item has a client id (`items[].id`). The SDK makes it with UUID v4 (or v7) when it captures the item. It never makes a new id for a retry.
- For an event, the id becomes `event_id`. The table `events` has a unique key on `(project_id, event_id)`. The worker drops a second event with the same id and counts it as a duplicate. The issue counters do not change.
- A server can count an event and not store it (section 7). Then the table has no row for its id. The server must remember the ids of these events for one full minute or more, so a retry does not change the counters. If this memory is full, or if the server started again, a retry can count two times.
- The HTTP handler does not look up the id. It answers `accepted` for a duplicate, as for a new item. Thus a retry after a lost answer is safe.
- A deploy has the same rule in its own table: `deploys` has a unique key on `(project_id, client_id)`. The server keeps the first deploy of an id and drops a second one. The release and its commit do not change for a duplicate.
- For the later item types, the same rule applies to their own table: a check-in and a feedback each have a unique key on `(project_id, client id)`.

---

## 9. Size limits

The constants of these limits are in `crates/ingest-core/src/limits.rs`.

| Item | Limit | When the input is larger |
|---|---|---|
| The body before decompression | 20 MiB (`http::MAX_BATCH_BYTES`) | `413 body_too_large` |
| The body after decompression | 20 MiB (`http::MAX_BATCH_BYTES`) | `413 body_too_large` |
| Items in one batch | 100 (`http::MAX_BATCH_ITEMS`) | `400 too_many_items` |
| The JSON of one item `data` | 1 MiB (`MAX_EVENT_BYTES`) | The item gets `item_too_large`. |
| The time to send the body | 30 seconds | `408 body_timeout` |
| A body that the server drains before an early answer | 50 MiB (`http::MAX_BODY_BYTES`) | The connection closes. |

The field limits of the model also apply: 10 exceptions, 250 frames, 100 breadcrumbs, 5 context lines, 8,192 characters for a message, 64 and 200 characters for a tag key and value, and a depth of 5 for a free-form value. `docs/event-model.md`, "Size limits", has the full list. The worker cuts a value over a limit.

An SDK must cut first, before it encodes the event. It must never serialize an unbounded object, because such an object can use all the memory of the app. The SDK serializer must stop at depth 5, at 1,024 characters for each free string, at 100 keys for each object, and at 1 MiB for each event.

---

## 10. The event item, version 1

`items[].type` is `event`. `items[].data` is the event.

### Order of lists

| List | Order |
|---|---|
| `exceptions` | Newest first: the exception that the app caught, then its cause, then the cause of the cause. This is the order of `$e->getPrevious()` in PHP and of `error.cause` in JavaScript. |
| `frames` | Newest first: the frame that threw, then its caller, and so on. This is the order of a PHP trace and of a JavaScript stack. |
| `breadcrumbs` | Oldest first: the order of time. |

The worker reverses `exceptions` and `frames` into the order of the model (oldest first). The grouping reads the model, so the order on the wire has no effect on the fingerprint.

### The function of a frame

`function` is the function that holds `line`. The frame that threw has the function that threw.

A PHP backtrace names each frame with the function that the line calls. An SDK must move each name to the next newer frame. Then the oldest frame (the `{main}` script) has no function. The contract suite tests this rule. Section 14 explains why the names matter for the grouping.

### Top-level fields

| Field | Type | Required | Notes |
|---|---|---|---|
| `timestamp` | time | SDK must send | The time of the capture. If it is missing, the worker uses `received_at`. |
| `level` | string | SDK must send | `debug`, `info`, `warning`, `error`, `critical` or `fatal`. If it is missing or unknown, the level is `error`. |
| `platform` | string | SDK must send | `php`, `javascript`, `node`, `python` or `other`. Pattern `^[a-z0-9_.-]{1,32}$`. If it is missing, the value is `other`. |
| `message` | object | see note | The log message. The event must have `message`, `exceptions`, or both. |
| `exceptions` | array | see note | 1 to 10 exceptions, newest first. |
| `stacktrace` | object | no | `{"frames": [...]}`, newest first. The stack of a message with no exception. |
| `logger` | string | no | The logger or the log channel, for example `stack`. Maximum 64 characters. |
| `transaction` | string | no | The route template, the job or the command, for example `POST /checkout/{order}` or `App\Jobs\SendInvoice`. Maximum 200 characters. |
| `server_name` | string | no | The host name. A server SDK sends the host name of the machine by default. The app can change it or turn it off with an option. A browser SDK does not send it. |
| `release` | string | no | For example `shop@2026.12.16+a1b2c3d` or a git SHA. Maximum 200 characters. |
| `dist` | string | no | The build of a release. Maximum 64 characters. |
| `environment` | string | no | For example `production`. Maximum 64 characters. |
| `user` | object | no | See `user`. |
| `request` | object | no | See `request`. |
| `breadcrumbs` | array | no | 0 to 100 breadcrumbs, oldest first. |
| `contexts` | object | no | See `contexts`. |
| `trace` | object | no | W3C trace ids, for later use. See `trace`. |
| `tags` | object | no | A map of string to string. Key maximum 64 characters, value maximum 200 characters. |
| `extra` | object | no | Free-form data, for example the context array of a Laravel log call. |
| `fingerprint` | array of strings | no | The grouping override. `{{ default }}` means the default hash. |
| `modules` | object | no | A map of package name to version. Off by default in the SDKs. |
| `debug_meta` | object | no | Protocol 1.4. The debug ids of the JavaScript files in the stack. See `debug_meta`. |

### `message`

| Field | Type | Notes |
|---|---|---|
| `formatted` | string | Required. The text with the parameters applied. Maximum 8,192 characters. |
| `template` | string | The text before the parameters, for example `Order {order} failed`. |
| `params` | array | The parameters. |

### `exceptions[]`

| Field | Type | Notes |
|---|---|---|
| `type` | string | The class, for example `RuntimeException` or `TypeError`. |
| `message` | string | The message of the exception. Maximum 8,192 characters. |
| `module` | string | The namespace or the module of the class. |
| `mechanism` | object | How the SDK captured the exception. |
| `mechanism.type` | string | Required in `mechanism`. For example `laravel.exception_handler`, `laravel.log`, `php.shutdown`, `onerror`, `onunhandledrejection`, `vue.error_handler`. |
| `mechanism.handled` | boolean | False when the app did not catch the exception. |
| `mechanism.synthetic` | boolean | True when the SDK made the exception, for example from a PHP fatal error. |
| `mechanism.data` | object | Free-form data. |
| `mechanism.source` | string | Protocol 1.3. The attribute of the parent exception that holds this exception, for example `__cause__`, `__context__`, `cause`, `exceptions[0]` or `errors[0]`. Maximum 64 characters. |
| `mechanism.exception_id` | integer | Protocol 1.3. The id of this exception in the event: its position in `exceptions`, from 0. |
| `mechanism.parent_id` | integer | Protocol 1.3. The `exception_id` of the parent exception. |
| `mechanism.is_exception_group` | boolean | Protocol 1.3. True when the exception is a group of exceptions, for example an `ExceptionGroup` in Python or an `AggregateError` in JavaScript. |
| `frames` | array | 0 to 250 frames, newest first. |

Each exception has `type`, `message`, or both.

### Linked exceptions and exception groups (protocol 1.3)

An exception can link to other exceptions. A cause is a link to one older exception, for example `__cause__` in Python or `cause` in JavaScript. A group links to each of its members. The list `exceptions` holds this tree.

When an event has more than one exception, an SDK of protocol 1.3 obeys these rules:

1. The first exception is the exception that the app caught. Its `mechanism` has `exception_id` 0 and no `parent_id`. If the SDK has no mechanism for it, it sends `{"type": "generic", "exception_id": 0}`.
2. Each other exception has a `mechanism` with the `type` `chained`, an `exception_id`, a `parent_id` and a `source`. It can also have `handled`.
3. The SDK walks the tree depth first. It adds an exception, then each member of its group in the order of the group, then its cause. Each member and each cause gets the same walk.
4. `exception_id` is the position of the exception in the list, from 0. Thus `parent_id` is always less than `exception_id`.
5. The SDK keeps the first 10 exceptions of the walk. A parent comes before its links, so each `parent_id` names an exception of the list.
6. The SDK does not add an exception two times. Thus a loop of causes ends.

With one exception, the SDK omits `source`, `exception_id` and `parent_id`. An exception group with no member still has `is_exception_group` true.

In Python, the SDK follows `__cause__` first. If the exception has no cause, the SDK follows `__context__`, unless `__suppress_context__` is true.

| Language | Link | `source` |
|---|---|---|
| Python | `raise error from cause` | `__cause__` |
| Python | An exception during the handling of another exception | `__context__` |
| Python | A member of an `ExceptionGroup` | `exceptions[<index>]` |
| JavaScript | `new Error(message, { cause })` | `cause` |
| JavaScript | A member of an `AggregateError` | `errors[<index>]` |
| PHP | `$exception->getPrevious()` | `previous` |

For example, the code raised a Python `ExceptionGroup` with two members from a `ConnectionError`:

```json
"exceptions": [
  { "type": "ExceptionGroup", "message": "checkout failed (2 sub-exceptions)", "mechanism": { "type": "excepthook", "handled": false, "exception_id": 0, "is_exception_group": true } },
  { "type": "ValueError", "message": "bad card", "mechanism": { "type": "chained", "source": "exceptions[0]", "exception_id": 1, "parent_id": 0 } },
  { "type": "TimeoutError", "message": "bank timeout", "mechanism": { "type": "chained", "source": "exceptions[1]", "exception_id": 2, "parent_id": 0 } },
  { "type": "ConnectionError", "message": "bank down", "mechanism": { "type": "chained", "source": "__cause__", "exception_id": 3, "parent_id": 0 } }
]
```

A server of protocol 1.3 copies the four fields into the model (section 13). If the event has no `exception_id`, the server reads the list as a chain: the parent of each exception is the exception before it.

The grouping does not change (section 14). It hashes each exception of the list, also each member of a group. Thus a group with other members makes another issue.

The contract scenarios `exception_chain_source` and `exception_group` test these rules.

### `frames[]`

| Field | Type | Notes |
|---|---|---|
| `function` | string | The function that holds `line`, for example `App\Services\Payments::charge`. |
| `module` | string | The module, for example `shop.refunds` in Python. A PHP SDK does not send it. A browser SDK does not send it (the server makes it, section 13). |
| `file` | string | The path relative to the project root, or the URL of the script. |
| `abs_path` | string | The absolute path or the full URL. |
| `line` | integer | 1 or more. |
| `column` | integer | 1 or more. |
| `in_app` | boolean | Send it only when the user set an explicit in-app rule. If it is missing, the server applies its rule (`docs/event-model.md`, "In-app frames"). |
| `context` | object | The source lines. |
| `context.pre` | array of strings | At most 5 lines before `context.line`. |
| `context.line` | string | The line of the frame. Maximum 1,024 characters. |
| `context.post` | array of strings | At most 5 lines after `context.line`. |
| `vars` | object | The local variables or the arguments. The SDKs do not send them by default. |

The SDK omits `in_app` by default for a reason. The server rule is the rule that made the fingerprints of the existing issues. An SDK with its own rule can make a new fingerprint for the same error.

An app can set an explicit in-app rule with two options: a list to include and a list to exclude. Each entry is a path prefix or a module prefix. With such a rule, the SDK sets `in_app` for each frame:

- A frame that matches an exclude entry gets `in_app` false. An exclude entry wins over an include entry.
- A frame that matches an include entry gets `in_app` true.
- A frame that matches no entry has no `in_app`. The server rule applies to it.

The contract scenario `in_app_rule` tests this rule.

A server SDK sends `context` for each in-app frame with a file that it can read: the line of the frame, at most 5 lines before it and at most 5 lines after it. The app can send fewer lines with an option. A browser SDK does not send `context`. The contract scenarios `exception_basic` (PHP) and `source_context` test it.

### `debug_meta`

Protocol 1.4. A bundler plugin can put a debug id into a JavaScript file and into its source map. The id is a UUID. The field `debugId` of the map and the comment `//# debugId=<id>` of the file hold it, as in the debug id proposal for ECMA-426.

```json
"debug_meta": {
  "images": [
    {
      "type": "sourcemap",
      "code_file": "https://shop.example.com/build/assets/app-3f9c2a1b.js",
      "debug_id": "85314830-023f-4cf1-a267-535f4e37bb17"
    }
  ]
}
```

| Field | Type | Notes |
|---|---|---|
| `images` | array | At most 100 images. |
| `images[].type` | string | `sourcemap`. |
| `images[].code_file` | string | The file. It is the same text as `abs_path` of the frames of the file, with no query and no fragment. 1 to 1,024 characters. |
| `images[].debug_id` | string | A lowercase UUID with hyphens. |

An SDK obeys these rules:

- It sends one image for each file that has a debug id and a frame in this event.
- It sends no image for a file with no frame in this event.
- If no file of the stack has a debug id, it omits `debug_meta`.

The server obeys these rules:

- It keeps the first 100 images. If two images have the same `code_file`, the first one wins.
- It drops an image with another `type`, with no `code_file` or with a `debug_id` that is not a UUID. It drops a `debug_meta` with a wrong type. It never refuses the event for this field.
- It looks for the source map with the debug id first. If no map has the id, it looks for the map with the release.

The grouping does not read `debug_meta`. The contract scenario `debug_ids` tests the rules for an SDK.

### `breadcrumbs[]`

| Field | Type | Notes |
|---|---|---|
| `timestamp` | time | Required. |
| `type` | string | `default`, `http`, `navigation`, `query`, `error`, `user` or `debug`. If it is missing, the value is `default`. |
| `category` | string | For example `log`, `queue.job`, `http.client`, `ui.click`, `inertia.navigate`. |
| `message` | string | |
| `level` | string | Same values as the event `level`. If it is missing, the level is `info`. |
| `data` | object | Free-form data. An `http` breadcrumb has `method`, `url` and `status_code`. |

### `user`

| Field | Type | Notes |
|---|---|---|
| `id` | string or integer | The server makes a string. `events.user_id` gets it. Maximum 128 characters. |
| `email` | string | |
| `username` | string | |
| `name` | string | |
| `ip_address` | string | An IPv4 or IPv6 address. |
| `infer_ip` | boolean | The privacy flag. Default false. When true and `ip_address` is missing, the server fills `ip_address` from the client address of the request. |
| `data` | object | Other fields of the user. |

The SDKs send only `id` by default. `email`, `username`, `name` and the IP address need an option of the app (`send_user_email`, `send_user_ip` and similar). A later server setting "Do not store IP addresses" will remove `ip_address` for a project, also when the SDK sends it.

### `request`

| Field | Type | Notes |
|---|---|---|
| `method` | string | Uppercase. |
| `url` | string | The URL with no query string and no fragment. |
| `query` | object or string | An object of string to string or list of strings, or a query string with no `?`. |
| `headers` | object | A map of string to string. |
| `cookies` | object | The SDKs do not send cookies by default. |
| `body` | object, array or string | The request body. See the body policy. |
| `body_omitted` | string | Why the body is missing: `policy`, `too_large`, `binary` or `not_read`. |
| `env` | object | A map of string to string, for example `REMOTE_ADDR`. Off by default. |

The header allow list: by default, an SDK sends only these headers: `Accept`, `Accept-Language`, `Content-Type`, `Content-Length`, `Host`, `Origin`, `Referer`, `User-Agent`, `X-Request-Id` and `X-Forwarded-For`. The app can add names. The SDK never sends `Authorization`, `Cookie`, `Set-Cookie` or `Proxy-Authorization` unless the app adds them by name. The server scrubber filters these headers in all cases.

The body policy: the option `request_body` has these values.

| Value | Effect |
|---|---|
| `never` (default) | No body. `body_omitted` is `policy`. |
| `small` | A JSON or form body of 10 KiB or less, after the scrub of the SDK. |
| `always` | A JSON or form body of 64 KiB or less. A file upload or a binary body is never sent. |

The server PII rules (`docs/event-model.md`, "PII rules") run on each event, also when the SDK scrubbed it.

### `contexts`

`contexts` is an object of objects. These contexts have known fields. Each one can have more keys.

| Context | Fields | Sent by |
|---|---|---|
| `os` | `name`, `version`, `build`, `kernel_version` | Server SDKs, by default. `name` is the name of the OS, for example `Linux`, `Darwin` or `Windows`. `version` is the release of the OS. |
| `runtime` | `name`, `version` | All SDKs, for example `{"name": "php", "version": "8.4.2"}`. |
| `browser` | `name`, `version` | The browser SDK, when the browser gives `navigator.userAgentData`. Else the server can parse `User-Agent`. |
| `device` | `family`, `model`, `brand`, `arch` | The browser SDK, when known. |
| `framework` | `name`, `version`, `route_name`, `route_uri`, `action` | For example Laravel: `{"name": "laravel", "version": "13.2.0", "route_name": "checkout.store", "route_uri": "checkout/{order}", "action": "App\\Http\\Controllers\\CheckoutController@store"}`. Vue: `{"name": "vue", "version": "3.5.13", "component": "CheckoutForm", "lifecycle": "setup function"}`. |
| `job` | `name`, `id`, `queue`, `connection`, `attempts`, `max_tries` | A queue job, for example a Laravel job. |
| `command` | `name`, `exit_code` | A console command or a CLI task of any framework. For example: `php artisan orders:import`, a Click or Typer command in Python, or a command of a Node.js CLI. `name` is the name of the command, not the full command line. The arguments are not sent by default. The event `transaction` is the same name. |
| `app` | `name`, `start_time`, `memory_bytes` | Server SDKs. |

Each other key is a free context. A free context must be an object. The server drops a context that is not an object.

The contexts `mothtrap` and `rustybar` belong to the server. The server drops them when an SDK sends them.

### The scope of a request or a task

A server SDK keeps the user, the tags, the contexts, the fingerprint and the breadcrumbs in a scope. Each request, job or task gets its own scope, also when it runs at the same time as another one. For example, Node.js uses `AsyncLocalStorage` and Python uses `contextvars`. The data of one scope never goes into the event of another scope, and never goes into the global scope. The contract scenarios `queue_job` and `scope_isolation` test this rule.

### `trace`

| Field | Type | Notes |
|---|---|---|
| `trace_id` | string | 32 lowercase hex characters, as in W3C `traceparent`. |
| `span_id` | string | 16 lowercase hex characters. |
| `parent_span_id` | string | 16 lowercase hex characters. |

Mothtrap has no tracing. The ids let a later version join an error to a trace of another tool, for example an OpenTelemetry collector. The SDKs read `traceparent` from the incoming request when it is there. They do not make ids by default.

### Levels and OpenTelemetry

The levels map to the severity numbers of the OpenTelemetry logs data model. A later OTLP intake (section 12) uses this table.

| Level | OTel `SeverityNumber` |
|---|---|
| `debug` | 5 to 8 |
| `info` | 9 to 12 |
| `warning` | 13 to 16 |
| `error` | 17 to 20 |
| `critical` | 21 to 22 |
| `fatal` | 23 to 24 |

The exception fields follow the OpenTelemetry exception conventions: `type` is `exception.type`, `message` is `exception.message`, and `frames` is the parsed form of `exception.stacktrace`.

### A full example

```json
{
  "type": "event",
  "id": "b1c2d3e4-f5a6-4b7c-8d9e-0f1a2b3c4d5e",
  "data": {
    "timestamp": "2026-12-16T10:00:00.118Z",
    "level": "error",
    "platform": "php",
    "logger": "stack",
    "transaction": "POST /checkout/{order}",
    "server_name": "web-1",
    "release": "shop@2.4.0",
    "environment": "production",
    "exceptions": [
      {
        "type": "RuntimeException",
        "message": "Card declined",
        "mechanism": { "type": "laravel.exception_handler", "handled": false },
        "frames": [
          {
            "function": "App\\Services\\Payments::charge",
            "file": "app/Services/Payments.php",
            "abs_path": "/var/www/shop/app/Services/Payments.php",
            "line": 44,
            "context": {
              "pre": ["        if ($response->failed()) {"],
              "line": "            throw new RuntimeException('Card declined');",
              "post": ["        }"]
            }
          },
          {
            "function": "App\\Http\\Controllers\\CheckoutController::store",
            "file": "app/Http/Controllers/CheckoutController.php",
            "abs_path": "/var/www/shop/app/Http/Controllers/CheckoutController.php",
            "line": 30
          },
          {
            "function": "Illuminate\\Routing\\ControllerDispatcher::dispatch",
            "file": "vendor/laravel/framework/src/Illuminate/Routing/ControllerDispatcher.php",
            "abs_path": "/var/www/shop/vendor/laravel/framework/src/Illuminate/Routing/ControllerDispatcher.php",
            "line": 46
          }
        ]
      }
    ],
    "user": { "id": 42 },
    "request": {
      "method": "POST",
      "url": "https://shop.example.com/checkout/77",
      "headers": { "Accept": "text/html", "User-Agent": "Mozilla/5.0" },
      "body_omitted": "policy"
    },
    "breadcrumbs": [
      {
        "timestamp": "2026-12-16T09:59:59.900Z",
        "type": "http",
        "category": "http.client",
        "level": "error",
        "data": { "method": "POST", "url": "https://api.payments.example/charges", "status_code": 402 }
      }
    ],
    "contexts": {
      "runtime": { "name": "php", "version": "8.4.2" },
      "framework": { "name": "laravel", "version": "13.2.0", "route_name": "checkout.store", "route_uri": "checkout/{order}" }
    },
    "tags": { "tenant": "acme" }
  }
}
```

---

## 11. The JSON Schema

The schema is JSON Schema draft 2020-12. The protocol repo has it in `protocol/ingest-v1.schema.json`, and the server repo has it in `docs/ingest-v1.schema.json`. The CI of the protocol repo makes sure that the two files are the same for the pinned server tag. Each SDK test validates the batches of the SDK against it. The schema describes what an SDK must send. The server accepts more (section 1), so the schema is stricter than the server.

```json
{
  "$schema": "https://json-schema.org/draft/2020-12/schema",
  "$id": "https://github.com/amedina068/mothtrap-protocol/raw/main/protocol/ingest-v1.schema.json",
  "title": "Mothtrap ingest batch, protocol 1.4",
  "type": "object",
  "required": ["sent_at", "sdk", "items"],
  "properties": {
    "sent_at": { "$ref": "#/$defs/time" },
    "sdk": { "$ref": "#/$defs/sdk" },
    "items": {
      "type": "array",
      "minItems": 1,
      "maxItems": 100,
      "items": { "$ref": "#/$defs/item" }
    }
  },
  "$defs": {
    "time": {
      "type": "string",
      "format": "date-time",
      "pattern": "^\\d{4}-\\d{2}-\\d{2}T\\d{2}:\\d{2}:\\d{2}(\\.\\d{1,9})?(Z|[+-]\\d{2}:\\d{2})$"
    },
    "uuid": {
      "type": "string",
      "pattern": "^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$"
    },
    "level": { "enum": ["debug", "info", "warning", "error", "critical", "fatal"] },
    "stringMap": {
      "type": "object",
      "additionalProperties": { "type": "string" }
    },
    "sdk": {
      "type": "object",
      "required": ["name", "version"],
      "properties": {
        "name": { "type": "string", "pattern": "^(mothtrap|rustybar)\\.[a-z0-9_.]+$", "maxLength": 64 },
        "version": { "type": "string", "maxLength": 32 },
        "integrations": { "type": "array", "items": { "type": "string", "maxLength": 64 } },
        "packages": {
          "type": "array",
          "items": {
            "type": "object",
            "required": ["name"],
            "properties": {
              "name": { "type": "string", "maxLength": 128 },
              "version": { "type": "string", "maxLength": 32 }
            }
          }
        }
      }
    },
    "item": {
      "type": "object",
      "required": ["type", "id", "data"],
      "properties": {
        "type": { "type": "string", "pattern": "^[a-z_]{1,32}$" },
        "id": { "$ref": "#/$defs/uuid" },
        "data": { "type": "object" }
      },
      "allOf": [
        {
          "if": { "properties": { "type": { "const": "event" } } },
          "then": { "properties": { "data": { "$ref": "#/$defs/event" } } }
        },
        {
          "if": { "properties": { "type": { "const": "deploy" } } },
          "then": { "properties": { "data": { "$ref": "#/$defs/deploy" } } }
        }
      ]
    },
    "event": {
      "type": "object",
      "required": ["timestamp", "level", "platform"],
      "anyOf": [{ "required": ["message"] }, { "required": ["exceptions"] }],
      "properties": {
        "timestamp": { "$ref": "#/$defs/time" },
        "level": { "$ref": "#/$defs/level" },
        "platform": { "type": "string", "pattern": "^[a-z0-9_.-]{1,32}$" },
        "logger": { "type": "string", "maxLength": 64 },
        "transaction": { "type": "string", "maxLength": 200 },
        "server_name": { "type": "string", "maxLength": 256 },
        "release": { "type": "string", "minLength": 1, "maxLength": 200 },
        "dist": { "type": "string", "maxLength": 64 },
        "environment": { "type": "string", "minLength": 1, "maxLength": 64 },
        "message": { "$ref": "#/$defs/message" },
        "exceptions": {
          "type": "array",
          "minItems": 1,
          "maxItems": 10,
          "items": { "$ref": "#/$defs/exception" }
        },
        "stacktrace": {
          "type": "object",
          "required": ["frames"],
          "properties": { "frames": { "$ref": "#/$defs/frames" } }
        },
        "breadcrumbs": {
          "type": "array",
          "maxItems": 100,
          "items": { "$ref": "#/$defs/breadcrumb" }
        },
        "user": { "$ref": "#/$defs/user" },
        "request": { "$ref": "#/$defs/request" },
        "contexts": {
          "type": "object",
          "additionalProperties": { "type": "object" }
        },
        "trace": { "$ref": "#/$defs/trace" },
        "tags": {
          "type": "object",
          "propertyNames": { "maxLength": 64 },
          "additionalProperties": { "type": "string", "maxLength": 200 }
        },
        "extra": { "type": "object" },
        "fingerprint": {
          "type": "array",
          "minItems": 1,
          "items": { "type": "string", "maxLength": 200 }
        },
        "modules": { "$ref": "#/$defs/stringMap" },
        "debug_meta": {
          "type": "object",
          "required": ["images"],
          "properties": {
            "images": {
              "type": "array",
              "maxItems": 100,
              "items": {
                "type": "object",
                "required": ["type", "code_file", "debug_id"],
                "properties": {
                  "type": { "type": "string", "enum": ["sourcemap"] },
                  "code_file": { "type": "string", "minLength": 1, "maxLength": 1024 },
                  "debug_id": { "$ref": "#/$defs/uuid" }
                }
              }
            }
          }
        }
      }
    },
    "message": {
      "type": "object",
      "required": ["formatted"],
      "properties": {
        "formatted": { "type": "string", "maxLength": 8192 },
        "template": { "type": "string", "maxLength": 8192 },
        "params": { "type": "array" }
      }
    },
    "exception": {
      "type": "object",
      "anyOf": [{ "required": ["type"] }, { "required": ["message"] }],
      "properties": {
        "type": { "type": "string", "maxLength": 256 },
        "message": { "type": "string", "maxLength": 8192 },
        "module": { "type": "string", "maxLength": 256 },
        "mechanism": {
          "type": "object",
          "required": ["type"],
          "properties": {
            "type": { "type": "string", "maxLength": 64 },
            "handled": { "type": "boolean" },
            "synthetic": { "type": "boolean" },
            "data": { "type": "object" },
            "source": { "type": "string", "maxLength": 64 },
            "exception_id": { "type": "integer", "minimum": 0 },
            "parent_id": { "type": "integer", "minimum": 0 },
            "is_exception_group": { "type": "boolean" }
          }
        },
        "frames": { "$ref": "#/$defs/frames" }
      }
    },
    "frames": {
      "type": "array",
      "maxItems": 250,
      "items": { "$ref": "#/$defs/frame" }
    },
    "frame": {
      "type": "object",
      "properties": {
        "function": { "type": "string", "maxLength": 1024 },
        "module": { "type": "string", "maxLength": 256 },
        "file": { "type": "string", "maxLength": 1024 },
        "abs_path": { "type": "string", "maxLength": 1024 },
        "line": { "type": "integer", "minimum": 1 },
        "column": { "type": "integer", "minimum": 1 },
        "in_app": { "type": "boolean" },
        "context": {
          "type": "object",
          "properties": {
            "pre": { "type": "array", "maxItems": 5, "items": { "type": "string", "maxLength": 1024 } },
            "line": { "type": "string", "maxLength": 1024 },
            "post": { "type": "array", "maxItems": 5, "items": { "type": "string", "maxLength": 1024 } }
          }
        },
        "vars": { "type": "object" }
      }
    },
    "breadcrumb": {
      "type": "object",
      "required": ["timestamp"],
      "properties": {
        "timestamp": { "$ref": "#/$defs/time" },
        "type": { "enum": ["default", "http", "navigation", "query", "error", "user", "debug"] },
        "category": { "type": "string", "maxLength": 64 },
        "message": { "type": "string", "maxLength": 8192 },
        "level": { "$ref": "#/$defs/level" },
        "data": { "type": "object" }
      }
    },
    "user": {
      "type": "object",
      "properties": {
        "id": { "type": ["string", "integer"], "maxLength": 128 },
        "email": { "type": "string", "maxLength": 256 },
        "username": { "type": "string", "maxLength": 128 },
        "name": { "type": "string", "maxLength": 256 },
        "ip_address": { "type": "string", "maxLength": 45 },
        "infer_ip": { "type": "boolean" },
        "data": { "type": "object" }
      }
    },
    "request": {
      "type": "object",
      "properties": {
        "method": { "type": "string", "pattern": "^[A-Z]{1,16}$" },
        "url": { "type": "string", "maxLength": 2048 },
        "query": {
          "oneOf": [
            { "type": "string", "maxLength": 8192 },
            {
              "type": "object",
              "additionalProperties": {
                "oneOf": [{ "type": "string" }, { "type": "array", "items": { "type": "string" } }]
              }
            }
          ]
        },
        "headers": { "$ref": "#/$defs/stringMap" },
        "cookies": { "$ref": "#/$defs/stringMap" },
        "body": { "type": ["object", "array", "string"] },
        "body_omitted": { "enum": ["policy", "too_large", "binary", "not_read"] },
        "env": { "$ref": "#/$defs/stringMap" }
      }
    },
    "trace": {
      "type": "object",
      "properties": {
        "trace_id": { "type": "string", "pattern": "^[0-9a-f]{32}$" },
        "span_id": { "type": "string", "pattern": "^[0-9a-f]{16}$" },
        "parent_span_id": { "type": "string", "pattern": "^[0-9a-f]{16}$" }
      }
    },
    "deploy": {
      "type": "object",
      "required": ["release", "environment"],
      "properties": {
        "release": { "type": "string", "minLength": 1, "maxLength": 200 },
        "environment": { "type": "string", "minLength": 1, "maxLength": 64 },
        "started_at": { "$ref": "#/$defs/time" },
        "finished_at": { "$ref": "#/$defs/time" },
        "commit": {
          "type": "object",
          "required": ["sha"],
          "properties": {
            "sha": { "type": "string", "pattern": "^[0-9a-f]{7,40}$" },
            "repository": { "type": "string", "pattern": "^[A-Za-z0-9_.-]+/[A-Za-z0-9_.-]+$", "maxLength": 200 }
          }
        },
        "name": { "type": "string", "minLength": 1, "maxLength": 200 },
        "url": { "type": "string", "pattern": "^https?://", "maxLength": 2048 }
      }
    }
  }
}
```

A test in the server repo compares the numbers in this schema with `crates/ingest-core/src/limits.rs`.

---

## 12. Other item types

All item types use the same batch, the same key and the same answers. A server that does not know a type answers `unsupported_item_type` for the item and adds a `Mothtrap-Rate-Limits` entry with the reason `unsupported`.

| Type | Protocol | Mothtrap | Keys | Purpose |
|---|---|---|---|---|
| `event` | 1.0 | v0.4.0 | server, browser | Errors and log messages. |
| `deploy` | 1.2 | v0.6.0 | server | A release went to an environment. |
| `check_in` | 1.5 | later | server | A cron or a scheduled task started, passed or failed. |
| `feedback` | 1.6 | later | server, browser | A user wrote what happened. |
| `log` | later | not planned | server | Log lines as a product, in the OTel log data model. |
| `session` | later | not planned | server, browser | Release health (crash-free sessions). |
| `attachment` | later | not planned | server | A file with an event. |

Source maps are not an item type. A CI job uploads them with an API token to the REST API (`/api/v1`), not with an ingest key.

### `deploy` (protocol 1.2)

A deploy script sends one `deploy` item after a release goes to an environment. `php artisan mothtrap:deploy` sends it in a Laravel app.

```json
{
  "type": "deploy",
  "id": "5d6e7f80-9a1b-4c2d-8e3f-4a5b6c7d8e9f",
  "data": {
    "release": "shop@2026.12.16+a1b2c3d",
    "environment": "production",
    "started_at": "2026-12-16T09:58:00Z",
    "finished_at": "2026-12-16T10:00:00Z",
    "commit": {
      "sha": "a1b2c3d4e5f60718293a4b5c6d7e8f9012345678",
      "repository": "owner/shop"
    },
    "name": "forge #123",
    "url": "https://forge.example.com/deployments/123"
  }
}
```

| Field | Required | Rule |
|---|---|---|
| `release` | yes | The release name, 1 to 200 characters. Use the same value as the `release` of the events. |
| `environment` | yes | The environment name, 1 to 64 characters. Use the same value as the `environment` of the events. |
| `started_at` | no | RFC 3339 time when the deploy started. |
| `finished_at` | no | RFC 3339 time when the deploy ended. |
| `commit` | no | The commit of the release. If the SDK does not know the commit, it omits the object. |
| `commit.sha` | yes, in `commit` | The commit SHA: 7 to 40 lowercase hex characters, `^[0-9a-f]{7,40}$`. Send the full 40 characters. A short SHA can match more than one commit. |
| `commit.repository` | no | The repository as `owner/name`, `^[A-Za-z0-9_.-]+/[A-Za-z0-9_.-]+$`, maximum 200 characters. Not a URL. |
| `name` | no | A label for people, 1 to 200 characters, for example the deploy tool and its run number. |
| `url` | no | The page of the deploy in the deploy tool. `http://` or `https://`, maximum 2,048 characters. |

The server does these steps for each new deploy:

1. It makes the `releases` row of the project when it does not exist. It sets `released_at` to the deploy time when the release has no `released_at`. Thus the release resolve rule ("resolve in next release") knows a release before its first event.
2. It makes the `environments` row when it does not exist.
3. It writes one row into the table `deploys`. The deploy time is `finished_at`, else `started_at`, else the time when the server received the batch. The server does not correct a deploy time with the clock correction of section 5.
4. If the deploy has a `commit`, the server writes `commit.sha` and `commit.repository` to the release, with the source `deploy`. The commit of a deploy wins over a SHA in the release name. When two deploys of one release name different commits, the newer deploy wins.
5. If the project has a repository link and `commit.repository` names another repository, the server logs a warning and keeps the deploy. The repository link stays the source of the code links.

The server checks a deploy before it accepts it. A deploy with no valid `release` or `environment`, or with a `commit` that breaks a rule of the table, gets `invalid_item`. The server reads an uppercase SHA as lowercase. A `started_at`, `finished_at`, `name` or `url` that breaks its rule does not refuse the deploy. The server drops that field.

The commit of an event comes from its release only. An event has no commit field. The order is: the commit of a deploy of the release, then a SHA in the release name, then nothing. Thus an app gets commit links when it sends a deploy with a commit, or when it uses the commit SHA as the release name.

### `check_in` (protocol 1.5)

This item type is planned. Protocol 1.4 does not have it.

```json
{
  "type": "check_in",
  "id": "7a8b9c0d-1e2f-4a3b-8c4d-5e6f7a8b9c0d",
  "data": {
    "monitor": "orders-import",
    "status": "in_progress",
    "run_id": "c0ffee00-1234-4abc-8def-0123456789ab",
    "duration_ms": 0,
    "environment": "production",
    "schedule": { "type": "crontab", "value": "0 3 * * *", "timezone": "UTC" },
    "margin_minutes": 5,
    "max_runtime_minutes": 30
  }
}
```

- `status` is `in_progress`, `ok` or `error`. A start and its end share one `run_id`.
- The first check-in of an unknown `monitor` makes the monitor, with its `schedule`.
- A scheduler task finds a missed run and a run over `max_runtime_minutes`. It writes an `issue_signals` row, so the alerts send it.
- The Laravel SDK will add a schedule macro: `$schedule->command('orders:import')->daily()->mothtrapMonitor()`.

### `feedback` (protocol 1.6)

This item type is planned. Protocol 1.4 does not have it.

```json
{
  "type": "feedback",
  "id": "9c8b7a6d-5e4f-4321-8abc-def012345678",
  "data": {
    "event_id": "b1c2d3e4-f5a6-4b7c-8d9e-0f1a2b3c4d5e",
    "name": "Ana",
    "email": "ana@example.com",
    "message": "The checkout page went blank after I clicked Pay.",
    "url": "https://shop.example.com/checkout/77",
    "timestamp": "2026-12-16T10:01:00Z"
  }
}
```

- `message` is required, maximum 4,096 characters.
- `event_id` links the feedback to an event and to its issue. The issue page shows it.
- The server scrubber runs on `message`.

### OTLP logs (later)

A later version can accept OTLP/HTTP JSON logs at `/api/ingest/v1/otlp/logs`. A log record with `exception.type` becomes an event. The level comes from `SeverityNumber` (section 10). This intake is not part of protocol 1.x until a decision of the owner.

---

## 13. The map to the internal event model

The normalizer `crates/ingest-core/src/normalize/mothtrap.rs` turns a v1 event into the model of `crates/ingest-core/src/model.rs`. The scrubber, the grouping, the trim and the store run after it.

The model has these values for the protocol v1:

- `Protocol::Rustybar` (`"rustybar"`).
- `Endpoint::Batch` (`"batch"`).

Thus `source` is `{"protocol": "rustybar", "endpoint": "batch"}`. The value `rustybar` keeps the name of protocol 1.0, because the stored events have it.

| v1 field | Model field | Rule |
|---|---|---|
| `items[].id` | `event_id` | Lowercase. If it is missing, a random UUID v4. |
| `timestamp` | `timestamp` | RFC 3339 to UTC with 6 fraction digits. Clock correction (section 5). If it is missing, `received_at`. |
| (server time) | `received_at` | The time when the server received the request. |
| `level` | `level` | Same values. Unknown or missing: `error`. |
| `platform` | `platform` | Missing: `other`. |
| `logger`, `transaction`, `server_name`, `release`, `dist`, `environment` | same names | The limits of the model apply. |
| `message.formatted` | `message.formatted` | |
| `message.template` | `message.message` | |
| `message.params` | `message.params` | |
| `exceptions` (newest first) | `exception.values` (oldest first) | The worker reverses the list. It keeps the newest 10. |
| `exceptions[].type` | `exception.values[].type` | |
| `exceptions[].message` | `exception.values[].value` | |
| `exceptions[].module` | `exception.values[].module` | |
| `exceptions[].mechanism` | `exception.values[].mechanism` | `type`, `handled`, `synthetic`, `data`. Protocol 1.3 adds `source`, `exception_id`, `parent_id` and `is_exception_group`. |
| `exceptions[].frames` (newest first) | `exception.values[].stacktrace.frames` (oldest first) | The worker reverses the list. |
| `stacktrace.frames` (newest first) | `stacktrace.frames` (oldest first) | The worker reverses the list. |
| `frames[].function` | `function` | |
| `frames[].module` | `module` | For `platform = javascript` with no module, see below. |
| `frames[].file` | `filename` | |
| `frames[].abs_path` | `abs_path` | |
| `frames[].line` | `lineno` | |
| `frames[].column` | `colno` | |
| `frames[].in_app` | `in_app` | If it is missing, the in-app rule of the server. |
| `frames[].context.pre`, `.line`, `.post` | `pre_context`, `context_line`, `post_context` | |
| `frames[].vars` | `vars` | |
| `breadcrumbs[]` | `breadcrumbs[]` | Same fields. Missing `type`: `default`. Missing `level`: `info`. |
| `user.id` | `user.id` | A number becomes a string. |
| `user.email`, `user.username`, `user.name` | same names | |
| `user.ip_address` | `user.ip_address` | |
| `user.infer_ip` = true | `user.ip_address` | The client address, when `ip_address` is missing. The flag is not stored. |
| `user.data` | `user.data` | |
| `request.method` | `request.method` | Uppercase. |
| `request.url` | `request.url` | A query string in the URL moves to `query_string`. |
| `request.query` (object) | `request.query_string` | `key=value` pairs, form-encoded, joined with `&`. A list value gives one pair for each value. |
| `request.query` (string) | `request.query_string` | The worker removes a leading `?`. |
| `request.headers`, `request.cookies`, `request.env` | same names | |
| `request.body` | `request.data` | |
| `request.body_omitted` | `contexts.mothtrap.request_body_omitted` | |
| `contexts.os`, `.runtime`, `.browser`, `.device` | same contexts | Typed fields. |
| `contexts.*` (other) | `contexts.*` | Free contexts, for example `framework`, `job`, `command`, `app`. |
| `trace.*` | `contexts.trace.*` | Lowercase hex. The worker drops a value with a wrong length. |
| `tags`, `extra`, `fingerprint`, `modules` | same names | |
| `debug_meta.images[]` | `debug_meta.images[]` | Same fields. The worker drops a bad image. |
| batch `sdk` | `sdk` | Copied into each event. |
| (route) | `source` | `{"protocol": "rustybar", "endpoint": "batch"}` |

### JavaScript frames and hashed bundle names

The name of a Vite bundle, for example `assets/app-3f9c2a1b.js`, changes after a deploy. The grouping uses the file basename when a frame has no `module`. Thus a frame with no `module` makes a new issue after a deploy.

For a v1 event with `platform = javascript`, the normalizer fills `module` of each frame that has none. It takes the path of the URL with no origin and no query, and removes a content hash from the file name. `https://shop.example.com/build/assets/app-3f9c2a1b.js` becomes `build/assets/app.js`.

### The tables and the spool

- An event writes into the tables `events`, `issues`, `event_tags`, `issue_hourly_counts`, `issue_environments`, `issue_releases`, `releases` and `environments`. `docs/schema.md` describes them.
- The spool has one record for each event item (`Meta` in `src/ingest/pipeline/worker.rs`). The record has the `protocol` and the `endpoint` of the model. A server older than v0.4.0 cannot read these records. Before a downgrade to such a version, let the spool drain.

---

## 14. Grouping

The grouping (`crates/ingest-core/src/grouping.rs`) reads the model, so the order on the wire has no effect on the fingerprint. `GROUPING_VERSION` is 1. The fingerprint comes from the first rule that applies:

1. The `fingerprint` of the event. `{{ default }}` in the list means the default hash.
2. If the event has an in-app frame: the type of each exception, and for each in-app frame the module (or the file basename) and the function. Line numbers do not count.
3. If the event has exceptions but no in-app frame: the type and the normalized message of the newest exception (the first exception on the wire).
4. If the event has no exception: the normalized message, from `message.template`, else from `message.formatted`.

These rules keep a fingerprint stable:

- A frame has the function that holds its line (section 10). A PHP SDK moves each name of a PHP backtrace one frame newer.
- The hash reads a PHP 8.4 closure name such as `{closure:App\Svc::call():9}` as `{closure}`, the name of PHP 8.3. Thus a line, a folder or a PHP upgrade does not make a new issue.
- The hash reads the module of a JavaScript frame with no content hash (section 13). Thus a new bundle name after a deploy does not make a new issue.
- An SDK omits `in_app` when the app set no in-app rule (section 10). Then the server rule decides, and each SDK gets the same in-app frames.

A second hash of all the frames lets an event join its issue when only the in-app flags changed. The worker finds the issue by the fingerprint, then by the second hash.

---

## 15. Versioning and compatibility

### Two version numbers

| Number | Where | Example |
|---|---|---|
| The major version of the protocol | The path | `/api/ingest/v1/` |
| The minor version of the protocol | The header `Mothtrap-Protocol`, both ways | `1.0`, `1.1`, `1.2`, `1.3`, `1.4` |

The Mothtrap version, for example v0.9.0, and the SDK versions, for example 1.2.3, are separate numbers. Each SDK README gives the oldest protocol minor that it needs and the oldest Mothtrap version that has it.

### Rules for a minor version (1.x)

A minor version can only add. These changes are allowed:

- A new optional field.
- A new item type.
- A new value of a free list, for example a new `mechanism.type` or a new context.
- A new error code. An SDK treats an unknown code with the action of its HTTP status.
- A higher limit.
- A new response header.

These changes need a new major version:

- A new required field.
- A field that changes its type or its meaning.
- A removed field, a removed item type or a removed error code.
- A lower limit.
- A change to the order rules of section 10.
- A change to the auth rules of section 3.

A change to a rule of SDK behavior that changes no request and no answer adds no version number. For example, the outage pause of section 7 came with the tag `protocol-v1.3.2`, and the protocol is still 1.3. `CHANGELOG.md` lists such a change.

### Rules for unknown data

- The server drops an unknown field. It does not refuse the event. Thus an SDK of protocol 1.4 works with a server of protocol 1.0, and the new fields have no effect. The server counts the dropped fields in a metric.
- The server refuses an unknown item type for each item, with `unsupported_item_type`. It does not refuse the batch.
- An SDK reads `Mothtrap-Protocol` from the answer, or `Rustybar-Protocol` when the answer has no `Mothtrap-Protocol`. It does not send an item type that the server minor version does not have.

### Rules for a new major version

- A server serves the old major and the new major together for at least 12 months.
- The old major answers with `Deprecation` and `Sunset` headers for that time.
- The docs give a migration page before the new major ships.

### Rules for the server

- A Mothtrap release that changes the protocol changes this file, the schema and the fixtures in the same PR.
- The golden pairs (`tests/fixtures/raw/` with a `rustybar-` or `mothtrap-` prefix) show the raw batch and the normalized event for each case.
- The SDK contract suite runs against each server release candidate.

---

## 16. Sources that we studied

We read the docs and the public behavior of the SDKs of other error trackers. We compared behavior only, and we copied no code.

The exception attributes (`exception.type`, `exception.message`, `exception.stacktrace`) and the log severity numbers come from OpenTelemetry. The trace fields come from W3C Trace Context.
<!-- protocol/PROTOCOL.md at protocol-v1.4.0: end -->

---

## The facts of this server

This section is part of the Mothtrap server repo. It is not part of the protocol copy above.

The v1 endpoint ships in v0.4.0 (protocol 1.0). Mothtrap v0.5.0 speaks protocol 1.1, v0.6.0 speaks protocol 1.2 with the `deploy` item, v0.9.0 speaks protocol 1.3 with the linked exceptions, and v0.12.0 speaks protocol 1.4 with the debug ids. An older server answers `POST /api/ingest/v1/batch` with a plain `404`.

Until v1.0.0, this server also accepts the names of protocol 1.0: the keys `rbs_` and `rbp_`, the request header `Rustybar-Protocol` and the SDK names `rustybar.*`. Each answer has `Mothtrap-Protocol` and `Rustybar-Protocol`, and `Mothtrap-Rate-Limits` and `Rustybar-Rate-Limits` with the same value. The stored values keep the names of protocol 1.0: `project_keys.kind` is `rustybar`, and `source.protocol` of a v1 event is `rustybar`. The events that this server stored before v0.5.0 keep `contexts.rustybar`.

### The grouping of this server

Section 14 gives the grouping rules of Mothtrap v0.9.2 and older. This server has new rules, which read the same fields of the event. `docs/event-model.md`, "Grouping", gives them. The `fingerprint` of an event wins, as before. The grouping also reads `mechanism.is_exception_group`, because the exceptions of a group have no fixed order.

When a frame has no `in_app`, this server also reads an entry script (`artisan`, `public/index.php`, `frankenphp-worker.php`, `manage.py`, `wsgi.py`, `asgi.py`) and a native frame with no file as not in-app. If the SDK sends `in_app`, the server keeps the value.

### The visitor of a browser event

An event of a browser key comes from the browser of the visitor, so the HTTP call has facts about the visitor. This server uses two of them:

- **The user agent.** If `request.headers` has no `User-Agent`, the server fills it from the HTTP call. An event of a server key does not get it, because that call has the user agent of the SDK.
- **The address.** The server fills `user.ip_address` only when `user.infer_ip` is true, as section 10 tells. An SDK with no permission to send the address sends no flag, so the server does not store the address.

The full event in the REST API and in the MCP answers has the browser, the system and the device from the `User-Agent` header. `docs/event-model.md`, "The client of the visitor", gives the rules.

This command sends an event as a browser does. Replace `mtp_...` with the browser key of the project:

```bash
curl -sS -X POST 'https://mothtrap.example.com/api/ingest/v1/batch?key=mtp_...' \
  -H 'Content-Type: text/plain' \
  -d '{"sdk":{"name":"curl","version":"1"},"items":[{"type":"event","data":{"level":"error","message":{"formatted":"Mothtrap browser test"},"user":{"infer_ip":true}}}]}'
```

### The Sentry and Rollbar routes

Mothtrap v0.8.0 and older also accepted the Sentry and Rollbar SDKs. Mothtrap v0.9.0 removed this support:

- v0.9.0 removes the routes `/api/{project_id}/envelope/`, `/api/{project_id}/store/` and `/api/1/item/`. A request to one of them gets the normal `404` of the app. `POST /api/ingest/v1/batch` is the only ingest route.
- The rows of `project_keys` with `kind` = `sentry` or `rollbar` stay in the database, but they open no route.
- v0.9.0 removes the grouping bridge between rollbar-php and the protocol v1, and the closure fallback of v0.3.3. The worker finds the issue of an event by its fingerprint, then by its secondary hash (section 14). An issue of a Rollbar SDK does not join the events of a Mothtrap SDK.
- The stored events of v0.8.0 and older keep their `source`: `source.protocol` can be `sentry` or `rollbar`. The dashboard shows them as they are.

### Linked exceptions and exception groups

The worker copies `source`, `exception_id`, `parent_id` and `is_exception_group` of each `exceptions[].mechanism` into `mechanism` of the model (protocol 1.3). It cuts `source` at 128 characters, the limit of the model. It keeps the ids as the SDK sent them, so an id is a position in the list on the wire, newest first. The worker does not add ids to an event with no `exception_id`.

The worker reads `debug_meta` as section 10 says (protocol 1.4). It also drops an image with a `code_file` of more than 1,024 characters. It removes the query and the fragment of a `code_file`, and it accepts a `debug_id` in uppercase or with no hyphens. An event finds only the source maps of its own project. A map that a build uploads after an event serves the next events after at most 30 seconds.

The issue page shows the exceptions in the order of the wire. If an exception has a `source`, the page shows the source and the type of the parent exception. If an exception has `is_exception_group` true, the page marks it as a group.

### The files of the protocol in this repo

| File | Content |
|---|---|
| `docs/ingest-v1.md` | This page. |
| `docs/ingest-v1.schema.json` | The JSON Schema of a batch. It is the same as `protocol/ingest-v1.schema.json` at the ref of the copy. The `$id` is the URL of the protocol repo. |
| `docs/api/ingest-v1.openapi.yaml` | The OpenAPI document of the endpoint. Its request body refers to the schema file. |
| `docs/api/ingest-v1.openapi.json` | The same document as JSON. A test keeps it the same as the YAML file. The app serves it at `/docs/ingest-v1.json`, with the URL of the instance and with the batch schema in `components.schemas`. |
| `docs/api/mothtrap.postman_collection.json` | The Postman collection. Its folder "Ingest v1" has a batch with the server key, a batch with the browser key in the query, a deploy with the server key, the CORS preflight and a note about gzip. The app serves it at `/docs/postman.json`. |
| `tests/fixtures/raw/rustybar-*.json` | The golden batches of protocol 1.0, with the old SDK names. `tests/fixtures/raw/pairs-v1.json` gives the expected normalized events in `tests/fixtures/events/rustybar-*.json`. |
| `crates/ingest-core/tests/protocol_v1.rs` | The tests of the copy, the schema limits, the golden batches and the anchors of this section. |

### Deploys

The worker writes each new deploy in a transaction of its own (`store::write_deploy`): the `releases` row and the `environments` row when they are new, one `deploys` row, `released_at` of the release when it has none, and the commit of the release for a deploy with a commit. A duplicate client id changes nothing. When `commit.repository` is not the repository link of the project, the worker logs a warning and keeps the deploy. A deploy record in the spool has version 3, so an older binary drops it. An event record keeps version 2.

### The limits

Each limit of section 9 is a constant in `crates/ingest-core/src/limits.rs`:

| Limit | Value | Constant or setting |
|---|---|---|
| The body, before and after decompression | 20 MiB | `limits::http::MAX_BATCH_BYTES` |
| The items in one batch | 100 | `limits::http::MAX_BATCH_ITEMS` |
| The JSON of one item `data` | 1 MiB | `limits::MAX_EVENT_BYTES` |
| The time for one read of the body | 30 seconds | `ingest::config::DEFAULT_BODY_TIMEOUT` |
| A body that the server drains before an early answer | 50 MiB | `limits::http::MAX_BODY_BYTES` |
| The events of a key or a project each minute | 1,000 | `rate_limit_per_minute` of the key or the project, else `MOTHTRAP_DEFAULT_RATE_LIMIT` |
| The requests with a key that is not valid, for each client address | 60 each minute | `FAILURES_PER_MINUTE` in `src/ingest/http/ratelimit.rs` |
| The events of one client address each minute with a browser key | 100 | `MOTHTRAP_BROWSER_RATE_LIMIT`. `0` turns the limit off. |

The schema describes what an SDK must send. For most fields, the schema limit is the same as the limit of the event model. `limits::v1` has the schema limits that are not the same as a model limit:

- The schema is stricter than the model for `sdk.name`, `sdk.version`, `sdk.integrations[]`, `sdk.packages[]`, `mechanism.type`, `mechanism.source` and `fingerprint[]`. The server accepts a longer value and the worker cuts it at the model limit.
- The schema accepts more than the model keeps for three fields. The server accepts the value that the schema allows, and the worker cuts it at the model limit:
  - `frames[].function`: the schema allows 1,024 characters. The model keeps 256 characters.
  - `breadcrumbs[].message`: the schema allows 8,192 characters. The model keeps 1,024 characters.
  - `request.query` as a string: the schema allows 8,192 characters. The model keeps 2,048 characters in `request.query_string`.

### The rate limits and their headers

Section 7 gives the rules. This server applies them as follows:

- Each accepted item, an event or a deploy, takes one token from the bucket of the key and from the bucket of the project. A repeat of an issue over its limit takes no token from them (see "The limit for each issue").
- A browser key also takes one token from the bucket of the client address. A browser key is public, so each visitor of a page can copy it. The address bucket stops one client before it uses the whole limit of the key and the project.
- An IPv6 address counts with its /64 network, as in the failure limit. A client with many networks can still get more tokens. The limits of the key and the project still apply to it.
- The address bucket applies only to browser keys. A server key has no address limit.
- When the server keeps 10,000 addresses and each of them has no token, a new address gets no address bucket. Thus many blocked addresses cannot block the other clients of a browser key.
- If the server knows no client address, the request has no address bucket. Behind a reverse proxy, set `TRUSTED_PROXIES`. Without it, all clients have the address of the proxy and share one bucket.

### The limit for each issue

Each project has a limit of events for each issue in one clock minute. The default is 100. The limit is in **Advanced** on the settings page of the project, and an empty field turns it off. A repeat is an event of an issue over this limit:

- The answer for a repeat is `accepted`. The server counts the repeat but does not store its details.
- A repeat takes no token from the bucket of the key and of the project. A repeat of a browser key takes a token from the bucket of the client address. If the request has no address bucket, the repeat of a browser key takes a token from the key and the project.
- The server keeps a repeat in memory for at most 2 seconds, not in the spool. So `accepted` can mean "counted in memory". A clean stop writes these counts. A process that is killed loses at most the counts of 2 seconds.
- The server knows a repeat only after it saw the limit of events of the project in the minute, and then the limit of events of the issue. So one loop can take tokens for two times the limit.
- The server does not look for repeats in an event of more than 64 KiB, or when the events of one key need more than 500 ms of CPU time in one second. These events take tokens as other events do.
- Each key has its own count, so the events of a browser key do not use the stored events of a server key.
- An SDK can send a batch again when it got no answer. The worker remembers the ids of the counted events for this minute and the minute before it, at most 50,000 ids for each project and 250,000 for all the projects in each minute. A retry in that time does not change a counter. Over these limits, or after a restart, a retry of an event with no stored details counts two times.

The headers:

- Each answer after the key check has `RateLimit-Limit`, `RateLimit-Remaining` and `RateLimit-Reset`, also a `400`, `408`, `413`, `415`, `500` or `503`. The values are of the bucket with the fewest whole tokens. When two buckets have no token, the values are of the bucket with the longer wait.
- When the key, the project and the server have no limit, the answer has none of the three headers.
- A `429 too_many_failures` gives the failure bucket of the client address: `RateLimit-Limit: 60` and `RateLimit-Remaining: 0`.
- An item that the rate limit refused has the code `rate_limited` and the path `/items/<index>`. The `202` answer has no `Retry-After`.

The entries of `Mothtrap-Rate-Limits` (and of `Rustybar-Rate-Limits`, with the same value):

| Answer | Entry |
|---|---|
| `429 rate_limited` | `<Retry-After>::key:rate_limited` for the bucket of the key or of the client address, `<Retry-After>::project:rate_limited` for the bucket of the project |
| `429 spool_full` | `10::server:spool_full` for a full spool, `10::project:spool_full` for a full share of the project |
| `429 too_many_failures` | `<Retry-After>::key` |
| `429 busy` | `1::server` |
| `503 cannot_store` | `10::server` |
| An `unsupported_item_type` item in a `202`, `422` or `429` | `86400:<types>:server:unsupported` |

The protocol has no reason for `too_many_failures`, `busy` and `cannot_store`, so these entries have no reason. The `unsupported` entry names at most 10 types. It names only a type that has the form `^[a-z][a-z0-9_]{0,31}$`, so that the header never holds other text of the request.

### Allowed origins

The copy above documents the allowed origins of a browser key in section 4, "Allowed origins". This server applies these rules:

- An owner or an admin edits a browser key on the Keys page and writes one origin on each line. The column `project_keys.allowed_origins` keeps the list (`docs/schema.md`).
- An entry is `https://host` or `https://host:port`. `http` is valid only for `localhost` and `127.0.0.1`. `https://*.example.com` matches exactly one label in front of `example.com`. A list has at most 20 entries.
- The server keeps each entry in lowercase, with no trailing slash and no default port. It drops empty and repeated entries.
- A server key cannot have a list. Null or an empty list allows each origin.
- With a list, a `POST` with no `Origin` header or with another origin gets `403 origin_not_allowed` before the server reads the body. The refusal has `Access-Control-Allow-Origin: *` and does not count in the failure limit of the client address.
- The answer to an allowed origin has that origin in `Access-Control-Allow-Origin`, and `Vary: Origin`.
- A preflight with the browser key in the query gets the same check. A refused origin gets `403 origin_not_allowed` with no CORS header. A preflight with no key in the query gets `*`.
- The key cache keeps the parsed list. A change on the Keys page reaches the ingest within 5 seconds.

### Error codes

Each code has an anchor on this page, for example `#invalid_key`. The `docs` URL of an error answer points to it. The URL is the page in the server repo, for example `https://github.com/amedina068/mothtrap/blob/main/docs/ingest-v1.md#invalid_key`. Thus the URL works for each instance, also when the instance does not serve its docs. Section 6 gives the cause and the SDK action of each code.

| Code | Status | Where | The value of this server |
|---|---|---|---|
| <a id="invalid_json"></a>`invalid_json` | `400` | Batch | |
| <a id="invalid_batch"></a>`invalid_batch` | `400` | Batch | |
| <a id="too_many_items"></a>`too_many_items` | `400` | Batch | More than 100 items. |
| <a id="missing_key"></a>`missing_key` | `401` | Batch | |
| <a id="malformed_key"></a>`malformed_key` | `401` | Batch | |
| <a id="invalid_key"></a>`invalid_key` | `403` | Batch | |
| <a id="key_disabled"></a>`key_disabled` | `403` | Batch | |
| <a id="key_in_query"></a>`key_in_query` | `403` | Batch | |
| <a id="server_key_in_browser"></a>`server_key_in_browser` | `403` | Batch | |
| <a id="origin_not_allowed"></a>`origin_not_allowed` | `403` | Batch and preflight | A browser key with allowed origins, and no `Origin` header or another origin. See "Allowed origins" above. |
| <a id="unknown_version"></a>`unknown_version` | `404` | Batch | |
| <a id="method_not_allowed"></a>`method_not_allowed` | `405` | Batch | |
| <a id="body_timeout"></a>`body_timeout` | `408` | Batch | 30 seconds for one read of the body. |
| <a id="body_too_large"></a>`body_too_large` | `413` | Batch | More than 20 MiB, before or after decompression. |
| <a id="unsupported_media_type"></a>`unsupported_media_type` | `415` | Batch | |
| <a id="unsupported_encoding"></a>`unsupported_encoding` | `415` | Batch | |
| <a id="no_item_accepted"></a>`no_item_accepted` | `422` | Batch | |
| <a id="rate_limited"></a>`rate_limited` | `429` | Batch and item | 1,000 events each minute by default. |
| <a id="spool_full"></a>`spool_full` | `429` | Batch | `Retry-After: 10`. |
| <a id="too_many_failures"></a>`too_many_failures` | `429` | Batch | 60 requests each minute for each client address. |
| <a id="busy"></a>`busy` | `429` | Batch | `Retry-After: 1`. |
| <a id="internal_error"></a>`internal_error` | `500` | Batch | |
| <a id="cannot_store"></a>`cannot_store` | `503` | Batch | |
| <a id="invalid_item"></a>`invalid_item` | `202` or `422` | Item | For a `deploy`, the path names the field that breaks a rule, for example `/items/0/data/commit/sha`. |
| <a id="unsupported_item_type"></a>`unsupported_item_type` | `202` or `422` | Item | This server accepts `event` and `deploy`. |
| <a id="item_type_not_allowed"></a>`item_type_not_allowed` | `202` or `422` | Item | A `deploy` with a browser key. |
| <a id="item_too_large"></a>`item_too_large` | `202` or `422` | Item | More than 1 MiB of JSON in `data`. |
