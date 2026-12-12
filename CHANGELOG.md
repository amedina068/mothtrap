# Changelog

All notable changes to this project are in this file.

The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and the project uses [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

## [0.1.1] - 2026-12-12

### Fixed

- **Ingest stall.** One event that the database refused (for example a NUL character on Postgres) stopped the worker, and the spool filled. Now the worker drops an event that the database refuses and writes the next events. It never drops an event when the database does not answer. The ingest also removes the NUL character from the event strings. `/healthz` reports the dropped events of each reason in `events_dropped_total`.
- **Dead-letter folder.** The worker tries an event with an unknown database error 5 times. Then it moves the event to `dead-letter/` in the spool folder (limit 64 MiB, the oldest files go first).
- **Spool size.** `rustybar:doctor`, `/up` and `get-ingest-health` count only the spool segment files, as the ingest does. Before, they also counted the cursor file and the other files in the spool folder.

### Security

- **No secrets in the access log.** The NGINX access log no longer keeps the setup token, the one-time login link or an invitation token. The request line and the `Referer` show `/setup`, `/login/link/<user>/[redacted]` and `/invitations/[redacted]`. (#16)

### Upgrade

- Pull the new image and start it with the same `/data` volume. No settings change.
- The `/healthz` key `ingest.events_dropped_total` is new. Its reasons are `damaged`, `no_project`, `invalid`, `too_large`, `db_refused`, `db_unknown` and `duplicate`.

## [0.1.0] - 2026-12-11

The first public release. rustybar is a self-hosted error tracker. The official Sentry and Rollbar SDKs send errors to it with no code change.

### Added

- **Ingest in Rust.** The Sentry envelope and store APIs (`/api/<project>/envelope/`, `/api/<project>/store/`) and the Rollbar item API (`/api/1/item/`). The ingest accepts the 3 Sentry auth sources, the `gzip`, `deflate`, `br` and `zstd` encodings, and the browser content types with CORS. It writes each event to a disk spool before it answers, so a restart loses no event.
- **Grouping.** The SDK fingerprint with `{{ default }}`, then the exception type and the in-app frames, then the normalized message. The same error with a different line number stays in one issue.
- **PII scrubbing.** Passwords, tokens, secrets, cookies, the `Authorization` header and card numbers become `[Filtered]` before the event is stored. The scrubber also reads the query of the request URL and of the breadcrumb URLs, form bodies sent as text, and the key words of each project.
- **Rate limits.** A default of 1,000 events each minute for each project, a limit for each key, and a `429` with `Retry-After` and `X-Sentry-Rate-Limits` or the `X-Rate-Limit-*` headers.
- **Dashboard.** Projects, keys (the DSN and the Rollbar tokens), the issue list with filters, search and sparklines, and the issue page with the exception chain, the source context, the breadcrumbs, the tags, the request, the contexts and a panel for the Laravel context of sentry-laravel.
- **Issue workflow.** Resolve, resolve in the next release, mute until a time, unresolve, assign and comment. A new event for a resolved issue makes a regression.
- **Alerts.** Rules for a new issue, a regression and an event threshold. Channels for email, Slack, Discord and a signed webhook.
- **Teams.** Members with the owner, admin and member roles, and invitations by a one-time link. Public sign-up is off.
- **REST API** at `/api/v1` with scoped tokens, and the OpenAPI document in `docs/api/openapi.yaml`.
- **Agent tools.** `rustybar:` commands with `--json` (`install`, `status`, `doctor`, `token:*`, `mcp:connect`, `project:*`, `user:*`). The product MCP server at `/mcp`, with tools that read issues and give the in-app code locations first. The instance-admin MCP server `rustybar-admin` over stdio.
- **One-minute install.** One Docker image with one `/data` volume and no required settings. SQLite is the default. Postgres 17 is the `postgres` profile of `docker-compose.yml`. Set `APP_DOMAIN` for automatic HTTPS from the built-in Caddy server. `install.sh` installs the container on a server.
- **SDK compat suite** in `compat/`. It runs 59 targets with the official Sentry and Rollbar SDKs for PHP, Laravel, Node, Python and the browser in CI on each pull request and each week.

### Security

- The ingest checks the key before it decompresses a body. Envelopes are limited to 20 MiB and 100 items.
- Webhook, Slack and Discord URLs cannot point to loopback, link-local, private or metadata addresses. Set `RUSTYBAR_ALLOW_PRIVATE_WEBHOOKS=true` for a private network.
- The app trusts only the built-in proxy and the host of `APP_URL`. Set `TRUSTED_PROXIES` and `TRUSTED_HOSTS` for other proxies and hosts.
- The pages send a content security policy and the standard security headers.

### Known limits

- Source maps, cron monitors, user feedback, tracing, logs and session replay are not in this release. The ingest accepts attachments and drops them.
- Some Rollbar SDKs do not wait for `Retry-After` after a `429` (#18).
- The open items for v0.2 have the `v0.2` label.

[Unreleased]: https://github.com/amedina068/rustybar/compare/v0.1.1...HEAD
[0.1.1]: https://github.com/amedina068/rustybar/releases/tag/v0.1.1
[0.1.0]: https://github.com/amedina068/rustybar/releases/tag/v0.1.0
