# The SDK compat suite

Until v1.0.0, rustybar accepts the official Sentry and Rollbar SDKs. A user changes only the DSN or the endpoint. This suite is the proof that these SDKs work with rustybar with no code change. The rustybar SDKs have their own contract suite in `rustybar-protocol`.

Each case is a small app with a real SDK. The app runs in its own Docker container, next to the rustybar image under test. The suite reads what rustybar stored and compares it with what the SDK sent.

## What runs

```
case container ──HTTP──> proxy (alias "rustybar") ──> rustybar-core (the image under test)
  (SDK + app)              writes requests.jsonl          SQLite on a new volume
                                                                  │
harness/compat.py <── sqlite3 in rustybar-core ────────────────────┘
```

- `run.sh` runs the unit tests of the harness, then `harness/compat.py`.
- `compose.yml` starts the rustybar image on a new volume and the recording proxy on the network `rustybar-compat`.
- `harness/compat.py` creates the owner with `install --legacy-keys --json`. Then it creates one project for each target with `project:create --legacy-keys --json`, and one more project with a rate-limited key for the 429 check. The DSN and the Rollbar URLs come from this output. A `post_client_item` token is added for rollbar.js. It runs each case container and checks the result.
- `harness/proxy.py` sends each request to rustybar and writes one JSON line for each request. A failed check uses this log to name the request, for example "the SDK got 404 from POST /api/2/envelope/".
- `harness/store.py` is the only code that reads the results. Today it reads the SQLite database in the container with `sqlite3`, and it decodes `events.payload`. When `/api/v1` exists, a second class with the same methods can read the API.

## The checks

These are the checks of section 10 of the plan. Each target gets one row in the result table.

| Check | Passes when |
|---|---|
| `sdk_200` | Each request of the SDK got a 2xx, and the SDK logged no error. |
| `issue` | The issue exists with the expected title, culprit, and level. The event has the environment `compat` and the release `<case>@1.0.0`. |
| `stacktrace` | The frame of the function that threw is there, with `in_app` true, and with its source line. Framework frames have `in_app` false. |
| `context` | The breadcrumbs, the tags, the user id, and the request URL and method are there. |
| `pii` | The stored event has none of the three secrets of the run: the password field, the session cookie, and the `Authorization` token. |
| `dedupe` | 10 equal errors make 1 issue with `times_seen` 10 and 10 stored events. |
| `rate_limit` | The key has a limit of 2 events each minute. After the first `429`, the SDK sends nothing until `Retry-After` is over. |
| `case_run` | The case container stopped with exit code 0. This row shows only on a failure. |

A cell can also show `gap`. A gap is a known limit of the SDK, not of rustybar, and it does not fail the run. The case file names the limit and its evidence. For example, `sdk_ignores_retry_after` in `case.json`: the `rate_limit` check then needs only the `429` with `Retry-After` from rustybar. The report lists each gap under the table.

The `harness` row needs no SDK. It checks the install output, the public answer of `GET /healthz` through the proxy (only `{"status":"ok"}`), the full health JSON on `127.0.0.1:8080` in the container (`healthz_full`), the proxy log, and a read of the database. The app serves the ingest routes and `/healthz` in its own process. The ingest routes accept any `Host` header, and the dashboard answers 400 to a host that is not the host of `APP_URL`.

`tests/ingest/compat.rs` replays the SDK requests of `tests/fixtures/raw` through the test app, for the `sdk_200`, `issue`, `stacktrace`, `context`, `pii`, `dedupe`, `rate_limit` and `harness` checks. It needs no Docker. The suite here still needs an image of the Laravel for Rust app.

Some cases turn off an SDK feature that hides what rustybar does. The comment in the case file says why:

- The Dedupe integration of the Sentry JavaScript SDKs, and `ignoreDuplicateErrors` of Rollbar, drop equal errors before they leave the app. The `dedupe` check tests the grouping of rustybar, so these cases turn them off.
- The Rollbar cases set `scrub_fields` (or `scrubFields`) to an empty list, so the `pii` check tests the scrubber of rustybar. The Sentry SDKs filter some values on the client by default. For these SDKs, the `pii` check proves that the stored event is clean.

The browser frames have no source context, because source maps come in v0.2. The browser cases do not check it.

## The cases

| Case | SDK | Scenarios |
|---|---|---|
| `php-sentry` | `sentry/sentry` (plain PHP, `php -S`) | checkout error 10 times, burst |
| `php-rollbar` | `rollbar/rollbar` (plain PHP) | checkout error 10 times, burst |
| `laravel-13` | `sentry/sentry-laravel` on Laravel 13 | HTTP error 10 times, failed queue job, Artisan command, scheduled task, burst |
| `laravel-12` | `sentry/sentry-laravel` on Laravel 12 | the same as `laravel-13` |
| `rollbar-laravel` | `rollbar/rollbar-laravel` on Laravel 13 | HTTP error 10 times, burst |
| `node-sentry` | `@sentry/node` with Express | checkout error 10 times, burst |
| `node-rollbar` | `rollbar` with Express | checkout error 10 times, burst |
| `python-flask` | `sentry-sdk` with Flask | checkout error 10 times, burst |
| `python-django` | `sentry-sdk` with Django | checkout error 10 times, burst |
| `python-rollbar` | `pyrollbar` with Flask | checkout error 10 times, burst |
| `browser` | `@sentry/browser`, `@sentry/vue`, `@sentry/react`, `rollbar.js` | uncaught error 10 times with console and fetch breadcrumbs, unhandled rejection, React error boundary, burst |

The `browser` case has a matrix: 4 SDKs, 3 browsers (Chromium, Firefox, WebKit), and 4 variants. That is 48 targets. The variant is a mode of the proxy:

- `plain`: the request of the browser with no change.
- `gzip` and `br`: the proxy compresses the body and sets `Content-Encoding`. A browser cannot set this header with no CORS preflight, so the proxy does it.
- `textplain`: the proxy sets `Content-Type: text/plain;charset=UTF-8`, the content type of a request with no CORS preflight.

The page and the rustybar URL have different origins, so each browser does the real CORS checks. The rate-limit burst runs for each SDK in Chromium with the `plain` variant.

## Run all cases

You need Docker and Python 3.11 or later. The suite installs nothing on the host.

1. Build the rustybar image from this repo, or use an image that you have:

   ```
   compat/run.sh --build
   compat/run.sh --image ghcr.io/amedina068/rustybar:latest
   ```

2. Read the table at the end of the output. The exit code is 0 when each check passes, 1 when a check fails, and 2 when the suite cannot run.

The logs and the results go to `compat/.results/<time>/`, or to the folder of `--out`:

- `results.md` and `results.json`: the table and each check with its message.
- `case-<name>.log`: the output of the case container.
- `proxy/requests.jsonl`: each request of each SDK, with the status and the start of the response.
- `stack.log`: the log of rustybar and of the proxy.

## Run one case

Give the case name, or the start of a target id:

```
compat/run.sh --list
compat/run.sh php-sentry
compat/run.sh browser/sentry-vue
compat/run.sh browser/rollbar-js/webkit/br
```

Useful options:

- `--keep`: do not stop the stack. Then open rustybar on <http://127.0.0.1:48201> and the proxy on <http://127.0.0.1:48200>.
- `--capture`: save the first 5 request bodies of each target in `proxy/bodies/`. Use it to see what an SDK sent.
- `--latest`: install the latest SDK versions, not the pinned versions.
- `COMPAT_SKIP_UNIT=1`: do not run the unit tests of the harness first.

To run only the unit tests of the harness:

```
cd compat && python3 -m unittest discover -s harness/tests -t .
```

## Add an SDK

1. Make a folder in `compat/cases/`, for example `compat/cases/go-sentry/`.
2. Add the app and a `Dockerfile`. The build context is `compat/cases`, so the Dockerfile can copy `_shared/`.
3. Commit a lock file for the app: `composer.lock`, `package-lock.json`, or `requirements.txt` with exact versions.
4. Add an `ARG COMPAT_LATEST=0`. When it is `1`, the Dockerfile installs the latest SDK version.
5. Write the container command so that it does these steps:
   - Print `COMPAT-VERSION: <package> <version>` for each SDK package.
   - Send one error 10 times to `COMPAT_SENTRY_DSN`, or to `COMPAT_ROLLBAR_ENDPOINT` with `COMPAT_ROLLBAR_TOKEN`. Use `_shared/send-checkout.sh` for an HTTP app. It sends the three secrets of the `pii` check.
   - Send `COMPAT_BURST` errors, one each 0.5 s, in one process, to `COMPAT_LIMITED_SENTRY_DSN` or `COMPAT_LIMITED_ROLLBAR_TOKEN`.
   - Print `SDK-ERROR: <text>` when the SDK logs an error. In the burst, print `SDK-LOG` instead, because a 429 is the expected result there.
   - Print `COMPAT-FAIL: <text>` when the case cannot run.
6. Write `case.json` with the expected issue of each scenario. Copy a case of the same protocol.
7. Add the versions of the SDK to `compat/versions.lock`.
8. Add the case to a group in `.github/workflows/compat.yml` and `compat-weekly.yml`.
9. Run `compat/run.sh <case>`.

The environment of each case container:

| Variable | Value |
|---|---|
| `COMPAT_SENTRY_DSN` | `project.dsn` with the proxy part: `http://<key>@rustybar:8080/c/<tag>/<mode>/<project id>` |
| `COMPAT_ROLLBAR_TOKEN` | A token with the scope `post_server_item` |
| `COMPAT_ROLLBAR_CLIENT_TOKEN` | A token with the scope `post_client_item` |
| `COMPAT_ROLLBAR_ENDPOINT` | `project.rollbar.endpoint` (`.../api/1/`), for rollbar-php, rollbar-laravel and pyrollbar |
| `COMPAT_ROLLBAR_ITEM_URL` | `project.rollbar.item_url` (`.../api/1/item/`), for rollbar.js and rollbar (Node) |
| `COMPAT_LIMITED_*` | The same values for the rate-limited project |
| `COMPAT_ENVIRONMENT`, `COMPAT_RELEASE` | `compat` and `<case>@1.0.0` |
| `COMPAT_SECRET_PASSWORD`, `COMPAT_SECRET_COOKIE`, `COMPAT_SECRET_TOKEN` | The random secrets of the run |
| `COMPAT_BURST` | The count of errors in the burst |
| `COMPAT_TARGETS` | JSON with all of the values above for each target. A case with a matrix reads it. |

The orchestrator puts the `/c/<tag>/<mode>` part into each URL after the host. It is for the proxy. The proxy removes it before it sends the request to rustybar.

## The weekly run

`.github/workflows/compat.yml` runs the suite with the pinned versions each Thursday, on each release tag and release candidate tag (`v*`), on a pull request that changes `compat/`, and by hand. `.github/workflows/compat-weekly.yml` runs it each Monday with `--latest`. When a check fails, the weekly job opens one issue for each SDK and failed check, for example `compat-weekly: @sentry/vue fails pii`. It opens no second issue while an issue with the same title is open.
