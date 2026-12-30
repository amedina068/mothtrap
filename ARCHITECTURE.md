# Mothtrap Architecture

## Overview

Mothtrap is a self-hosted error tracker. The Mothtrap SDKs send errors to it.

The Mothtrap SDKs (`mothtrap/mothtrap-laravel`, `mothtrap/mothtrap-php`, `@mothtrap/browser`, `@mothtrap/vue`, `@mothtrap/react`, `@mothtrap/node`, `mothtrap` for Python, `mothtrap` for Rust and `github.com/amedina068/mothtrap-go`) send to the ingest protocol v1 (`POST /api/ingest/v1/batch`, `docs/ingest-v1.md`). v0.4.0 deprecated the routes of the Sentry and Rollbar SDKs, and v0.9.0 removed them. The stored events of v0.8.0 and older can come from these SDKs. The dashboard still shows them.

One Laravel for Rust application serves the ingest routes of the SDKs, the dashboard, the API, the CLI and the MCP server. The ingest receives the events, groups them into issues and writes them to the database of the app. The app sends the alerts.

**Tech stack:**

- Laravel for Rust (`laravel-rust` 0.7.0, on Axum and Tokio) for the app and the ingest (`src/ingest/`). The crate `crates/ingest-core` has the event model, the normalization, the PII scrubber, the grouping and the payload codec.
- Inertia 3, React 19, TypeScript, Vite, Tailwind CSS 4 and shadcn/ui on Radix for the dashboard. SSR is off.
- SQLite with WAL mode by default, Postgres 17 as an option. Mothtrap does not support MySQL.

v0.2.0 and older versions were a Laravel PHP app. The tag `php-final` is the last PHP commit.

The one-container Docker image uses SQLite and the database queue. The tests run on SQLite and on Postgres 17.

This file describes the code on `main`. When you change a table, a route group, the event pipeline or the runtime, change this file in the same pull request.

For the visual rules of the dashboard, read [DESIGN_SYSTEM.md](DESIGN_SYSTEM.md). For the contribution rules, read [CONTRIBUTING.md](CONTRIBUTING.md). For the contract of the tables that the ingest writes and the dashboard reads, read [docs/schema.md](docs/schema.md).

---

## Domain Concepts

| Concept | Description |
|---------|-------------|
| **User** | A person who logs in. The `is_owner` flag marks the person who runs the instance. A user belongs to one or more organizations. |
| **Organization** | The tenant. It owns the projects, the teams and the notification channels. Each member has the role `owner`, `admin` or `member` (pivot `organization_user`). |
| **Team** | A group of users in an organization. A restricted project opens only for its teams, the admins and the owners. A user can be in many teams, and a project can have many teams. |
| **Project** | Receives the events of one app. It has the PII rules, a rate limit and the event retention. |
| **ProjectKey** | A Mothtrap key (`kind = rustybar`, scope `server` with the prefix `mts_` or `browser` with the prefix `mtp_`. A key of v0.4.0 keeps its prefix `rbs_` or `rbp_`. The stored kind keeps the old name), a Sentry public key (`kind = sentry`) or a Rollbar access token (`kind = rollbar`, scope `post_server_item` or `post_client_item`). The database holds only a digest of a server key. Since v0.9.0, a Sentry key or a Rollbar token stays in the database, but it opens no route. The dashboard, the REST API, the MCP servers and the CLI do not show it. |
| **Issue** | A group of events with the same fingerprint. It has a status (`unresolved`, `resolved`, `muted`), the level of its most severe event, counters and the first and last release. Its short id is the prefix of `MOTHTRAP_ISSUE_PREFIX`, a dash and the issue id, for example `MOTH-48213`. |
| **Event** | One accepted error. The normalized payload is a compressed JSON blob. The searchable fields are columns. |
| **EventTag** | One tag of an event, with copies of `project_id` and `issue_id` for a search with no join. |
| **IssueHourlyCount** | The count of events of an issue in one hour, for the charts. |
| **IssueSignal** | The outbox from the ingest to the alert dispatcher: `new_issue`, `regression`, `threshold` or `escalation` (an event raised the level of an issue). |
| **Release**, **Environment** | The releases and the environments that the SDKs sent for a project. A release can have a commit. |
| **SourceMap** | One source map of a release that a CI job uploaded through `/api/v1`. The content is a file on disk. |
| **Deploy** | A release that went to an environment, from a `deploy` item of protocol 1.2 or from the REST deploy route. It can have a commit. The commit of a deploy becomes the commit of its release. |
| **ProjectRepository** | The GitHub repository link of a project. The stack frames of the project get code links to the files on GitHub. A link can also have the GitHub id of the repository and the GitHub installation that reads it. |
| **GithubApp** | The GitHub App of the instance on one GitHub host. The instance owner creates it from a manifest. Its private key, client secret and webhook secret are encrypted with `APP_KEY`. |
| **GithubInstallation** | An installation of the GitHub App, linked to one organization. |
| **IssueSuspectCommit** | One of up to 3 commits that can be the cause of a new issue. `FindSuspectCommits` writes them from the GitHub API. `issue_suspect_lookups` keeps the state of the last lookup of each issue. |
| **IssueCommitReference** | A commit whose message names an issue in a fix reference, for example `Fixes MOTH-42`. The deploy scan writes it, and resolves the issue in the release of the deploy. `deploy_commit_scans` keeps the scan state of each deploy with a commit. |
| **AlertRule** | A rule of a project: the trigger, the threshold, the environment and the cooldown. |
| **NotificationChannel** | An email, chat, PagerDuty or webhook target of an organization. `ChannelType` in `src/alerts/senders/mod.rs` has the types. |
| **alert_incidents** | The open incidents in PagerDuty: at most one for each channel and issue. |
| **alert_incident_closes** | The closes that wait until PagerDuty takes them. |
| **IssueComment**, **IssueActivity** | The comments and the history of an issue. |
| **IssueTicket** | A ticket of an issue in an outside tracker: a GitHub issue, a Linear issue, a Shortcut story or a Jira issue that Mothtrap created, or the URL of a ticket that a member linked. |
| **OrganizationIntegration** | A tracker that an organization connected with a key: Linear, Shortcut or Jira. The key is encrypted with `APP_KEY`. |

---

## Database Schema

The app owns every migration (`database/migrations/`). The ingest never runs DDL. `docs/schema.md` lists each column that the ingest reads or writes, and who writes it. Most tables also have `created_at` and `updated_at`.

### Accounts and organizations

```
users
├── id, name, email, password, email_verified_at, is_owner (bool)
└── two_factor_secret, two_factor_recovery_codes, two_factor_confirmed_at, remember_token

organizations
└── id, name, slug (unique)

organization_user
└── organization_id (FK), user_id (FK), role (owner|admin|member)

teams                         team_user
└── organization_id (FK),     └── team_id (FK), user_id (FK)
    name, slug

project_team                  (the teams that can open a restricted project)
└── project_id (FK), team_id (FK)
```

### Projects

```
projects
├── id, organization_id (FK), team_id (FK, nullable, not used), name, slug, platform
├── is_restricted (bool, default false)
├── grouping_version, scrub_defaults (bool), scrub_rules (json), scrub_allow (json), hide_emails (bool, default false)
└── rate_limit_per_minute, issue_limit_per_minute (default 100), event_retention_days (default 90), issues_deleted_at

project_event_losses          (primary key: project_id, hour, reason; written by Rust)
└── project_id (FK), hour, reason, count, last_at

project_keys
├── id, project_id (FK), name, kind (rustybar|sentry|rollbar), public_key (unique: a browser key, or the digest of a server key)
└── scope, is_active, rate_limit_per_minute, last_used_at (written by Rust)

releases                      environments
├── project_id, version,      └── project_id, name, is_hidden
│   released_at
└── commit_sha, commit_source, commit_repository

deploys                       (written by Rust, protocol 1.2)
├── id, project_id (FK), release_id (FK), client_id (uuid, unique in a project)
├── environment, commit_sha, commit_repository, name, url
└── started_at, finished_at, deployed_at, created_at

source_maps                   (unique: release_id, name; with no release: project_id, debug_id)
├── id, project_id (FK), release_id (FK, nullable), name, source_file
├── debug_id (lowercase UUID, nullable), sha256 (names the file on disk), size
└── last_used_at, created_at, updated_at

project_repositories          (one for each project at most)
├── id, project_id (FK, unique), provider (github), web_url (default https://github.com)
├── owner, name, default_branch (default main), source_root
├── strip_prefixes (json list of text)
└── github_repository_id, github_installation_id (FK, null on delete), access_lost_at
```

### GitHub App

```
github_apps                   (one for each GitHub host)
├── id, web_url (unique), api_url, app_id, slug, client_id, owner_login, owner_type
├── credentials (encrypted JSON: private_key, client_secret, webhook_secret)
└── webhook_active, last_webhook_at, last_error, created_by_user_id (FK, null on delete)

github_installations          (one organization for each installation)
├── id, github_app_id (FK), organization_id (FK), installation_id (unique with the app)
├── account_login, account_type, repository_selection (all|selected)
└── suspended_at, removed_at, last_error, created_by_user_id (FK, null on delete)

github_webhook_deliveries     (the delivery ids of the last 7 days)
└── delivery_id (primary key), github_app_id (FK), event, received_at, result

issue_suspect_commits         (up to 3 for each issue, unique: issue_id + sha)
├── id, issue_id (FK, cascade), project_id, rank (1 to 3), sha, repository, url
├── message (first line), author_name, author_login, committed_at
└── file_path, line, reasons (json list), points, created_at

issue_suspect_lookups         (the last lookup of each issue)
└── issue_id (primary key, FK, cascade), status, checked_at, detail

issue_commit_references       (unique: issue_id + sha)
├── id, issue_id (FK, cascade), project_id (FK, cascade), repository, sha
├── source (push|pull_request|deploy_scan), pull_request_number, url
└── message (first line), author_login, release, created_at

deploy_commit_scans           (one for each deploy with a commit)
└── deploy_id (primary key, FK, cascade), project_id (FK, cascade), status,
    commits, resolved, detail, created_at, checked_at
```

`github_apps.credentials` is a plain text column that holds the output of `laravel::crypt::encrypt`. A lost `APP_KEY` does not stop the load of the row. `GithubApp::read_credentials` then gives an error, and `doctor` reports `key_unreadable`.

### Issues and events

```
issues
├── id, project_id, fingerprint (unique in a project), secondary_hash, grouping_version
├── title, culprit, level, platform
├── status (unresolved|resolved|muted|deleted), is_regression, regressed_at, resolved_at
├── resolved_in_release, muted_until, mute_condition, mute_target, assigned_user_id (FK), deleted_at
└── first_seen, last_seen, times_seen, times_sampled, users_seen, first_release, last_release

events
├── id, project_id, issue_id, event_id (uuid, unique in a project)
├── received_at, occurred_at, environment, release, level, platform, user_id
└── payload (gzip JSON blob), payload_size

event_tags                    issue_hourly_counts
└── event_id, project_id,     └── issue_id, project_id, hour, count
    issue_id, key, value          (primary key: issue_id, hour)

issue_sampled_counts          (primary key: issue_id, bucket, level, environment)
└── issue_id (FK), bucket (10 seconds), level, environment, count

discarded_groups              (unique: project_id, fingerprint)
├── id, project_id (FK), fingerprint, secondary_hash, grouping_version, title, culprit, level
└── events, last_event_at, discarded_by_user_id (FK, null on delete), created_at

issue_environments            issue_releases
└── project_id, issue_id,     └── project_id, issue_id, release
    environment                   (primary key: issue_id, release)
    (primary key: issue_id, environment)

issue_clients                 (primary key: issue_id, key, value)
└── project_id, issue_id (FK), key (browser, os or device), value, last_seen_day
```

### Alerts and collaboration

```
alert_rules
├── project_id, name, trigger (new_issue|regression|threshold)
└── threshold_count, threshold_window_minutes, environment, cooldown_minutes, is_active, last_fired_at

notification_channels         alert_rule_channel
└── organization_id, type,    └── alert_rule_id, notification_channel_id
    name, config (encrypted),
    is_active, last_error

alert_rule_issues             (primary key: alert_rule_id, issue_id)
└── alert_rule_id (FK), issue_id (FK), last_fired_at

alert_incidents               (primary key: notification_channel_id, issue_id)
└── notification_channel_id (FK), issue_id (FK), dedup_key, opened_at

alert_incident_closes
└── notification_channel_id (FK), dedup_key, created_at, failed_at

alert_rule_windows            (primary key: alert_rule_id, browser)
└── alert_rule_id (FK), browser (bool), started_at, sent, held, issues (JSON list)

issue_signals
└── project_id, issue_id, kind, event_id, alert_rule_id, data, created_at, processed_at, attempts

issue_comments                issue_activity
└── issue_id, user_id, body   └── issue_id, user_id, type, data, created_at

issue_tickets                 (unique: issue_id, provider, external_id)
├── id, issue_id (FK), project_id (FK), provider (github|linear|shortcut|jira), external_id, external_key
└── url, title, linked (bool), created_by_user_id (FK, null on delete)

organization_integrations     (unique: organization_id, provider)
├── id, organization_id (FK), provider (linear|shortcut|jira), config (encrypted), display_name
└── settings (JSON), last_error, created_by_user_id (FK, null on delete)
```

The app encrypts `notification_channels.config` and `organization_integrations.config` with `APP_KEY`.

The schema marker is the last migration that the ingest needs (`EXPECTED_MIGRATION` in `src/ingest/store/schema.rs`). The ingest worker writes to the database only when the `migrations` table has its row. If a new migration changes a table in `docs/schema.md`, set `EXPECTED_MIGRATION` to its name. `tests/database.rs` checks that the migration exists.

### Framework tables

`cache`, `cache_locks`, `jobs`, `job_batches`, `failed_jobs`, `sessions` and `password_reset_tokens` come from the framework migrations (`0001_01_01_*`).

---

## Model Relationships

```
Organization ─┬─< organization_user >─ User
              ├─< Team ─< team_user >─ User
              ├─< Team ─< project_team >─ Project
              ├─< NotificationChannel
              ├─< GithubInstallation >── GithubApp
              ├─< OrganizationIntegration
              └─< Project ─┬─< ProjectKey
                           ├─< Release ─< Deploy, SourceMap
                           ├─< Environment
                           ├── ProjectRepository
                           ├─< AlertRule >─< NotificationChannel
                           └─< Issue ─┬─< Event ─< EventTag
                                      ├─< IssueHourlyCount
                                      ├─< IssueSignal
                                      └─< IssueComment, IssueActivity, IssueTicket, IssueCommitReference
```

Most tables have a model in `src/models/`. Only `User` and `Project` have a factory. `OrganizationInvitation` holds the open invitations of an organization. `support::event_payload` decodes the payload blob of an event.

---

## Application Layers

Handlers in `src/http/handlers/` stay small. A handler validates the input, calls an action, a service or a query, and answers.

### Actions (`src/actions/`)

The write operations.

- `create_instance_owner`: creates the owner, the first organization and the first project. The setup page and `install` both use it. `create_first_owner` takes a cache lock and checks again in the transaction, so two requests cannot make two owners.
- `alert_rules`: checks, creates and changes the alert rules. The dashboard and the REST API use `RuleInput`, and a `PATCH` puts its fields on the stored rule and checks the result with the same rules. `create_missing_alert_rule` is for `create-alert-rule`: a second call returns the rule that exists.
- `create_project`: creates a project with a Mothtrap server key and a browser key, so an SDK can send at once.
- `invitations::invite`: makes an invitation link (7 days) for an email and a role. The Members page and the `invite-user` MCP tool use it. The table keeps only the SHA-256 of the token.
- `sso_login`: decides who can log in with the identity provider, and links or makes the user. The top of the file has the rules in order. `confirm` checks that the person at the provider is the logged-in user. `let_link_again` is the write of `user:sso`.
- `email_verification`: verifies the email of a link under the lock of the user row. The framework updates by the id only, so an email that changes at the same time counts as verified there.
- `issues`: resolve, unresolve, mute, assign, comment on and delete an issue. The dashboard, the REST API and the MCP server use the same actions. The MCP server has no delete. `issues::tickets` creates, links and unlinks the tickets of an issue.
- `purge_issues`: deletes the rows of the deleted issues in small steps. `discarded_groups` stops a discard. "Mute, delete and discard" below gives the rules.
- `project_repositories`: saves or removes the repository link of a project.
- `linear_integration`, `shortcut_integration`, `jira_integration`: check the key with the tracker, and save the default team, or the project and the type. `tracker_connection`: the writes that they share (save, remove, and the record of a key that the tracker refused).
- `device_authorizations`: the device login of the client CLI (RFC 8628). `start` makes a device code and a user code, `find_pending`, `approve` and `deny` serve the approval page, `poll` answers the CLI, and `prune` deletes the expired rows. "Device login" below gives the rules.
- `last_owner`, `members`, `project_keys`, `alert_rules`, `notification_channels`, `two_factor`, `delete_project`, `prune_events` and `unmute_issues`: the other writes of the dashboard and the CLI.

### Services and queries (`src/services/`, `src/queries/`)

| Module | Role |
|-------|------|
| `services::instance_setup` | The first-run state. Setup is necessary while the `users` table is empty. The setup token is an HMAC of `APP_KEY` and a random nonce in `/data/.secrets/setup_nonce` (mode 600). The start script runs `setup-url --rotate` on each start, so a setup URL from an old log stops working. |
| `services::login_link` | A one-time signed login URL (15 minutes) with a nonce in the cache. `install` and `demo` return it. The link replaces the password only. A user with two-factor authentication on must pass the two-factor challenge after the link. |
| `services::sso` | The login with OpenID Connect. `discovery` reads the document of the provider at the first login and keeps it for one hour. `exchange` makes the state, the nonce and the PKCE values, and changes the code for the tokens. The social login of the framework does this too, but it sends the client secret only in the form. `transport` sends each request with a time limit and a size limit, and follows no redirect. `claims` checks the ID token. `can_use_password` gives the rule for each password path. |
| `services::app_url` | Absolute URLs on `APP_URL`. Each link that leaves the app, for example in an email, uses it. |
| `services::api_tokens` | The API tokens of the REST API and the MCP servers, in the Sanctum 4 format of v0.2.0, so old tokens keep working. |
| `services::two_factor` | TOTP codes and recovery codes. The secret and the codes are encrypted with `APP_KEY`, in the format of v0.2.0. |
| `services::sdk_snippets` | Reads `resources/data/sdk-snippets.json` and replaces the placeholders with the values of a project. It also makes the README block. |
| `services::project_access` | Finds a project for the current user. A project of another organization answers 404. The web routes and the REST API use it through the extractors of `http::access`. The MCP tools call `find_by_reference`, `find_in_instance` and `find_issue`. A slug of more than one organization gives an error with the choices. |
| `services::short_ids` | The short id of an issue: `<prefix>-<issue id>`, for example `MOTH-48213`. The issue id is unique in the instance, so the short id has no project part, no column and no migration. The issue page, the issue list, the REST API and the MCP tools show it as `short_id`. A full visit of the issue list with a short id of the project in `query` opens the issue. A partial reload of the rows only filters, so a search that the user still types does not leave the list. Each MCP tool accepts the short id in `issue_id`. |
| `services::code_links` | The code link of a stack frame: `{web_url}/{owner}/{name}/blob/{commit or branch}/{path}#L{line}`. `queries::issue_detail` adds `source_url` and `source_ref` to each frame, so the issue page, the REST API and the MCP server show the same links. "Code links" below gives the rules. |
| `services::release_commits` | The commit of a release: `releases.commit_sha`, else a SHA in the release name. |
| `queries::deploys` | The deploy rows of a release with their commit links, `previous`: the last deploy before a release in an environment, with another commit, and `previous_before`: the same for one deploy. |
| `integrations::github` | The GitHub App: the JWT, the installation tokens, the REST and GraphQL calls, the SSRF guard, the webhook, the suspect commits, the fix references (`refs`) and the tickets. "GitHub App", "Suspect commits", "Resolve by commit" and "Tickets" below give the rules. |
| `actions::deploys` | The deploy of the REST API: the rules of `ingest_core::deploy::parse_strict`, then the write of the ingest (`store::write_deploy`). A replay with the same `id` writes nothing. |
| `actions::issues::commits` | A commit with a fix reference acts on one issue of a project: the reference row, the rules of a user choice, and the state change with `Actor::Commit`. "Resolve by commit" below gives the rules. |
| `integrations::linear` | The Linear GraphQL calls, the URL parser of Linear issues and the error texts. "Tickets" below gives the rules. |
| `integrations::shortcut` | The Shortcut REST calls, the URL parser of stories and the error texts. |
| `integrations::jira` | The Jira REST calls, the URL parser of issues, the Markdown to Atlassian Document Format conversion and the error texts. |
| `integrations::tracker_http` | The only network path of the Linear, the Shortcut and the Jira calls. |
| `services::issue_tickets` | The ticket providers of a project, the draft of a new ticket and the `tickets` field. "Tickets" below gives the rules. |
| `services::suspect_commits` | The state of the suspect commit lookup of an issue, the queue of `FindSuspectCommits`, the limit of 100 lookups for each project in each hour, and the `suspect_commits` value of the issue page, the REST API and the MCP server. |
| `queries::project_overview` | The health, the members and the channels of a project, for the REST API and the MCP tool `get-project`. It has no secret and no email of a member. `ChannelType::public_target` shows only the host of a URL, because each other part of a webhook URL can be a secret. |
| `queries::channels::for_new_rule` | The channels of a rule that an agent adds: the channels of the general rules of the project, else the only channel of the organization. It never reads the channels of another project, because such a channel can belong to another client. In all other cases, `NoChannel` says why a person must act. |
| `queries::*` | The read queries that do not fit one model, for example the issue list, the issue detail and the project stats. |

### Console commands (`src/console/`)

`src/console/envelope.rs` writes the JSON shape of the agent contract: `{"ok":true,"command":"...","schema":1,"data":{},"errors":[]}`. The exit codes are `0` success, `1` failed, `2` bad input and `3` conflict.

The commands are `install`, `setup-url`, `status`, `doctor [--fix]`, `token:create|list|revoke`, `mcp:connect`, `user:list`, `user:password`, `user:sso`, `project:create|list|keys`, `demo`, `events:prune`, `issues:unmute`, `integrations:prune`, `source-maps:prune`, `alerts:dispatch`, `openapi` and `mcp:start`. Run `mothtrap list` for the full list.

### Ingest health

`services::ingest_health` reads `/healthz` of the server over HTTP, because a command runs in another process. `status` and `doctor` show the result. `MOTHTRAP_INGEST_HEALTH_URL` changes the URL. `MOTHTRAP_INGEST=false` turns the check off.

---

## Instance Setup

1. On the first start with an empty database, the start script of the image makes `APP_KEY` in `/data/.secrets/app_key` (mode 600). On each start, it runs the migrations.
2. The ready service prints the setup URL as the last log line: `→ Open http://localhost:8080/setup?token=...`.
3. While no user exists, the `setup` middleware (`src/http/middleware/setup.rs`) sends `GET /` and `GET /login` to `/setup`, and `/register` goes to `/setup`.
4. `/setup` shows the form only for the correct token. Without the token, it shows the commands that print the setup URL.
5. The form creates the owner, the organization and the first project. Then it logs the owner in and opens `/projects/<id>/first-event`.
6. After the first user exists, `GET /setup` goes to `/login`, `POST /setup` answers 404, and `/register` answers 404.

`install --name --email` does the same from the CLI and returns a one-time login link.

---

## The Event Pipeline

```
SDK ──HTTP──> app :8000 ──/api/ingest/v1/batch──> ingest handlers (src/ingest/http)
                 │                                                          │
                 │                                                 spool on MOTHTRAP_SPOOL_DIR
                 │                                                          │
                 │                                       ingest-worker tick: normalize, scrub,
                 │                                       fingerprint, write in batches
                 │                                                          │
                 └──everything else──> dashboard, API <────── database ─────┘
```

1. The HTTP handler reads the key. The v1 route reads `Authorization: Bearer <key>`, or the `key` query parameter for a browser key. It finds the project in a memory cache and applies the rate limit of the project and of the key. The v1 route (`POST /api/ingest/v1/batch`) also applies a limit to each client address of a browser key. It accepts the first events of a batch that fit the limits, and refuses the other events one by one. "Storm protection" below gives the limit for each issue and the count of the lost events.
   A browser key can have a list of allowed origins (`project_keys.allowed_origins`). The key cache keeps the parsed list with the key (`support::allowed_origins::OriginList`), so the check parses no JSON. With a list, the v1 route refuses a request with no `Origin` header or with another origin (`403 origin_not_allowed`, before the body read). The answer to an allowed origin echoes it in `Access-Control-Allow-Origin` with `Vary: Origin`. A preflight with the key in the query gets the same check in `batch::preflight`.
2. The handler decodes the body (`gzip`, `deflate`, `br`, `zstd`) on a blocking thread and writes the raw item to the spool. The server decodes two bodies at the same time for each CPU, and at most half of them for one project (`ingest::decode`). Then it answers `202`. A full spool or a rate limit answers `429` with `Retry-After`.
3. The `ingest-worker` tick runs every 50 ms in the server process. It reads the spool and normalizes the v1 event into one event model on a blocking thread. A spool record of a Sentry or Rollbar route that a v0.8.0 server wrote counts as an invalid event, and the worker drops it.
   A `deploy` item of protocol 1.2 (server key only) takes another path. The handler checks it with `ingest_core::deploy::parse` and writes a spool record of version 3 with `item = deploy`. The worker writes each deploy in a short transaction of its own (`store::write_deploy`): the release and the environment when they are new, one `deploys` row, `released_at` of the release when it has none, and the commit of a deploy with a commit (`commit_source = 'deploy'`). A duplicate client id changes nothing. When the deploy names another repository than the repository link, the worker logs a warning and keeps the deploy.
   The REST route `POST /api/v1/projects/{project}/releases/{version}/deploys` (`releases:write`) takes the same path with no spool. `actions::deploys::record` checks the body with `ingest_core::deploy::parse_strict`, which also refuses an optional field that breaks its rule. Then it makes the row with `NewDeploy::new`, writes it with `store::write_deploy` and calls the same warning. The `id` of the body is the client id, so a replay writes nothing and answers 200. The router has one name for each path segment, so the route reads the version from the `{release}` segment of the `GET` deploy list.
4. The worker applies the uploaded source maps to the JavaScript frames (see "Source maps").
5. The worker removes PII with the default rules (when `scrub_defaults` is true) and the `scrub_rules` of the project. The default rules do not filter the keys in `scrub_allow`. They filter email addresses only when `hide_emails` is true. The message for the hash keeps the rules of v0.10.0, so a change of the rules does not change the issues.
6. The worker computes the fingerprint (see "Grouping").
7. The worker reads a batch from the spool: up to 500 records, with at most 8 MiB together. A parsed event can be 40 times larger than its record. Thus the worker parses and finishes the records in groups of at most 1 MiB, or one larger record, and keeps only the compressed events. Then it writes in batches, one short transaction for each batch: insert the event and its tags, upsert the issue, add to `issue_hourly_counts`, and insert the new (issue, environment) and (issue, release) pairs. On SQLite, the transaction takes the write lock at its start (`BEGIN IMMEDIATE`). A write has a time limit of 60 seconds. If a batch reaches the limit, the next batch has one half of the records, down to one record. Each batch that the worker finishes makes the limit of records one quarter larger again. If one event reaches the limit alone, each next try has two times more time: 120, 240 and 480 seconds. After 4 time limits, the worker moves the event to the dead-letter folder. A try does not count if the database does not answer a ping. A wait for a lock ends at 30 seconds on Postgres and after the busy timeout on SQLite. Thus a locked database does not make the batch smaller.
8. The worker writes an `issue_signals` row for a new issue, a regression, a rise of the issue level or a threshold match. The level of an issue is the level of its most severe event. A regression sets it to the level of the event that opened the issue. An event that does not open a resolved issue does not change it. A threshold rule with a `min_level` counts only the events of that level or more severe, because the browser key is public and one forged `fatal` event raises the level of an issue.
9. The alert dispatcher reads the signals with `processed_at IS NULL`, sends the notifications and sets `processed_at`.

The `ingest-keys` tick reloads `projects`, `project_keys` and the threshold rules every 5 seconds when `MAX(updated_at)` or `COUNT(*)` changes. After such a reload, the next check reloads one more time: `updated_at` has whole seconds, so a change in the same second as the reload does not change the stamp. The ingest writes through the database layer of the app (`src/ingest/store/`), with the same connection and the same SQLite busy timeout.

### Storm protection

A loop sends the same error many times. It must not use the limit that the other issues need, and it must not fill the database.

1. **At the door.** The handler counts the events of each project in the clock minute. Up to `projects.issue_limit_per_minute` events, no signature can be over the limit, so the handler does no more work. Above this count, it makes the signature of each event on the blocking thread of the decode (`ingest_core::signature`, `http::issue_limit`).
2. **The signature.** The door calls the functions of the worker: the normalizer, then the scrub, the grouping and the trim (`ingest_core::finish`). The signature has the project, the key, the fingerprint, the secondary hash, the level, the release, the dist and the environment. A source map can change the event in the worker. So the signature of a script event also has each fact that the grouping can read after the map. Two events with one signature always go into one issue. An event that the door cannot read, or that has more than 64 KiB, has no signature and takes the usual path.
3. **The work.** The signatures of one key can use 500 ms of CPU time in one second (`http::sign_budget`). Over this budget, an event has no signature. Each event of a browser key needs a token of the client address, so the handler refuses the events over the free tokens before this work.
4. After `projects.issue_limit_per_minute` events of one signature in one clock minute, each next event is a repeat. It takes no token of the project and of the key. A repeat of a browser key takes a token of the client address, or of the key and the project when the request has no address bucket. The answer is `accepted`.
5. The server keeps the first repeat of a signature in memory, and 8 bytes for the id of each other repeat. The `ingest-counts` tick runs every 2 seconds. It writes one spool record for each signature, with the ids in `others`. The memory holds at most 20,000 signatures and 16 MiB. One project gets at most one tenth of each, and only an event with a token adds a signature. Over these limits, an event takes the usual path.
6. **The stop.** When the process gets the stop signal, the `ingest-stop` task writes the counts at once, and each later event goes into the spool. Thus a slow request that is open at the end does not lose the counts. A process that is killed loses at most 2 seconds of them.
7. **In the worker.** Two signatures can have one fingerprint, for example when only the line numbers differ. So the worker applies the same limit to each issue and key. An event over the limit only counts (docs/schema.md, "The limit of an issue"). An event that opens the issue, raises its level or fires a threshold rule is always stored.
8. **Retries.** An SDK sends a batch again when it got no answer. The worker keeps the hash of each counted id for the current minute and the minute before it (`pipeline::recent_ids`), and does not count an id two times. The memory has a limit of 50,000 ids for each project and 250,000 ids in each minute. Over the limit, or after a restart, a retry of an event with no row counts two times. A crawler, for example Googlebot, renders each page with the same random numbers, so its SDK gives the same id to different errors. Thus the worker makes the id of a crawler event from the SDK id and the bytes of `data` (`pipeline::worker::event_id`). A retry has the same `data`, so it stays a duplicate.

**Lost events.** Each refusal after the key check, and each event that the worker drops, adds to a counter in memory (`ingest::losses`). The `ingest-losses` tick adds the counters to `project_event_losses` every 2 seconds: one row for each project, hour and reason. It is not a part of `ingest-counts`, because the repeats must not wait for the database. The issue list shows them (`queries::event_losses`).

A regression: an event for a resolved issue sets `status = unresolved` and `is_regression = true` in the same transaction. If `resolved_in_release` is set, only an event from another release is a regression. A muted issue gets its events, and an event can end its mute (see "Mute, delete and discard").

### Mute, delete and discard

**Mute.** The "Mute" button has one behavior: the issue is quiet until it gets clearly worse (`actions::issues::worse`). The issue comes back when 60 minutes have 10 times the events of its busiest hour before the mute, and at least 50 events. The events with no details count too. The busiest hour comes from the hourly counts of 30 days. When the error started a short time before the mute, its rate now gives the hour. The rate is the highest one of the last 1, 2, 5 and 10 minutes, so a new storm of an old error does not end its own mute. The times of less than 10 minutes need 50 events. The menu beside the button has the other ends: a time, a number of events, and no end.

`ingest::store::mutes` ends the mute in the transaction of the event. First it compares the events after the mute with the target. Then it reads the counts of two clock hours, and only an issue near its target reads its events. So a muted loop costs one small read for each batch. On Postgres, more than one process can write, so the writer first locks the row of an issue with such a mute. Then the first record that reaches the target ends the mute. In a loop, one record can have many events, so the count in the alert can be higher than the target.

The command `issues:unmute` ends a mute with a time (`actions::unmute_issues`). For the alert rules, each issue that comes back is a regression, and the signal has the reason in `mute`. The issue page and the alert say why it came back. A mute with no end sends nothing, because only a person ends it.

**Delete.** An admin or an owner can delete an issue. The request changes only the issue row: it sets `deleted_at` and the status `deleted`, and it removes the two hashes. Each page and route hides the issue at once, and the next event of the error makes a new issue. The job `PurgeIssues` then deletes the rows of all the deleted issues: 500 events in each transaction, a wait as long as the transaction (on SQLite at least 100 ms), and at most 5 seconds in each run. So the ingest gets at least one half of the write time. After 5 seconds, the job queues its next run behind the waiting alerts. Each delete starts a new chain of runs, and the chain before it stops before its next step, so an alert waits for one run at most. The cache has the name of the newest chain. The daily prune starts a new chain when a deleted issue is older than one day. The server log keeps the issue id and the user id of each delete.

The first delete also sets `projects.issues_deleted_at`. A project with no issue left then does not look like a new project, and the setup guide does not come back.

**Discard.** "Delete and discard" also adds the hashes, the title and the culprit to `discarded_groups`, in the same transaction. They stay there until a person stops the discard. The ingest looks there only for an event that matches no issue, so a known error costs nothing more. An event of an inline script is the exception (see "Grouping"). It counts the event on the group and stores nothing. The event still uses the limits, because only the worker knows its group. The issue list says how many errors are discarded and how many events they had. Its link opens the page "Discarded errors", which has the list and one button to stop each discard.

### Alert delivery

The code is in `src/alerts/`, `src/jobs/` and `src/mail/`.

1. `alerts:dispatch --loop` runs `alerts::dispatcher::run`. A cache lock (`mothtrap:alert-dispatcher`, 120 s) lets one dispatcher run at a time. A pass refreshes the lock each 30 s. If a refresh fails, the pass stops before the next signal.
2. A pass reads at most 500 signals with `processed_at IS NULL`, in `id` order. It matches the active rules: the trigger, the threshold rule of the signal, the environment of the event, `min_level` and the cooldown of a threshold rule. A muted issue sends nothing.
   - **Cooldown.** A threshold rule sends at most one alert for each issue in `cooldown_minutes`. `alert_rule_issues` keeps the time of the last alert of each rule for each issue. The other triggers have no cooldown: an issue is new one time, and it comes back one time for each resolve.
   - **Window.** The first alert of a rule starts a window of 5 minutes (`WINDOW_MINUTES`). The first 10 alerts of the window go out one by one (`WINDOW_ALERTS`). The rule holds each later alert: it adds 1 to `alert_rule_windows.held` in the transaction of the signal. The first pass after the end of the window sends one message (`alert.held`) with the count, at most 5 of the held issues, and a link to the issue list. The highest level is first. The pass queues the message and then removes the window, so a failure sends the message two times, not zero times. The next alert starts a new window. A rule has one window for the events of the server keys and one for the events of the browser keys, because each person can copy a browser key. The window counts regressions too: after a bulk resolve, many issues can come back together. The rules "New issues" and "Regressions" have separate windows. If the rule is off or has no active channel at that time, the pass logs the count and sends nothing.
   - **An issue that gets worse.** When an event raises the level of an issue, its signal has `level` and `previous_level`. Each `new_issue` rule with a `min_level` above `previous_level` and not above `level` matches, so each rule alerts one time for each rise. A `regression` rule also matches when the issue is a regression. A rule with no `min_level` does not match, because it alerted for the new issue.
   - **Environment.** A `new_issue` or a `regression` rule compares its environment with the environment of the event of the signal. If an event of `staging` starts or raises an issue, a rule for `production` does not alert for it. A threshold rule counts only the events of its environment, so it does not have this limit.
   - **Link.** An alert for a rise or a threshold links to the event of the signal (`event.url` in the webhook body), because the issue page opens on the newest event. If the database does not have the event, the alert links to the issue. If the retention deletes the event after the alert, the link opens the newest event with a notice. `issue.url` is always the page of the issue.
3. In one transaction, the pass sets `processed_at` on the signal, queues one `SendAlertNotification` job for each channel, and sets `last_fired_at` on the matched rules. The transaction changes the signal only when `processed_at` is null, so two dispatchers never send the same signal. A `new_issue` signal of a project with a linked repository also queues `FindSuspectCommits` in this transaction, also when no rule matches. "Suspect commits" below gives the job. The queue gets the jobs after the commit. If the queue refuses a job at that time, the pass logs an error and does not run the signal again, so no channel gets the alert two times. If the process stops between the commit and the queue, that alert is lost. A signal with no match also gets `processed_at`. A signal that fails 5 times also gets `processed_at`.
4. The job sends through `alerts::deliver`. A failure writes a safe text to `last_error`. The text holds a status code, never the answer of the destination or an address.
5. The job has 3 tries, 10 s, 60 s and 300 s apart, and a 60 s limit. A permanent refusal fails the job with no other try. A permanent refusal is a reply of the mail service that asks for other settings, a 400, 401, 403 or 404 answer of Telegram, or a 400 answer of PagerDuty. A Telegram 429 with `parameters.retry_after` releases the job for that wait (at most 3600 s). A PagerDuty 429 releases the job for 60 s. The release counts as a try.

A channel can deliver when it is active, and when it is not an email channel on a server that sends no email. `queries::channels` has the one definition (`can_deliver`). The rules that a new channel joins, the channels of a new project, the messages after a save and the notices on the pages use it. A new channel of the channels page joins the rules of all the projects that reach no one. A new channel of the setup guide or of the alert rules joins only the rules of its project. The dispatcher sends to each active channel, so the log mailer still writes the emails to the log.

The Slack, Discord and webhook bodies are byte-identical to v0.2.0. `tests/alerts/golden.rs` compares them with bodies that v0.2.0 recorded. v0.2.0 had no Telegram channel, so `tests/fixtures/alerts/golden-telegram.json` records the first Rust body. `golden-cards.json` records the first cards of Teams and Google Chat.

The Teams sender (`alerts::senders::teams`) posts a message with one Adaptive Card of version 1.2 to a workflow. The event text is only in `TextRun` elements, because `TextBlock` and `FactSet` read markdown. The host of a workflow has a variable part, so `webhook_url` compares the end of the parsed host with a list from Microsoft. A workflow answers before it posts the card, so "Send a test" says only that Teams accepted the message.

The Google Chat sender (`alerts::senders::google_chat`) posts one card (`cardsV2`) and `fallbackText`, the plain text for the notification of a phone. The text of a card is HTML, so each event value escapes `&`, `<` and `>`. The message has no `text`, because `text` reads the markup of Chat, for example a mention, and the documentation has no escape for it. The message has no thread, because Chat notifies only the people who follow a thread.

Both senders cut each value, so the message stays under the limit of the service: 28 KB for Teams and 32,000 bytes for Google Chat.

The Telegram sender (`alerts::senders::telegram`) posts to `https://api.telegram.org/bot<token>/sendMessage` with the HTML parse mode and no link preview. The text escapes `&`, `<` and `>` in each event value. Each value is cut before the escape, so the text stays under 4096 characters and no cut breaks an entity. The sender reads only `description` and `parameters` of an error answer, and maps them to a fixed safe text.

The PagerDuty sender (`alerts::senders::pagerduty`) posts to `https://events.pagerduty.com/v2/enqueue`, or to `events.eu.pagerduty.com` for the region `eu`. The event text has no markup and each value is cut, so an event stays far below the 512 KB of the API. `actions::alert_incidents` owns the incidents:

- **Open.** The send locks the issue, reads its status and adds the row of `alert_incidents` in one transaction. If the issue is resolved, muted or deleted, the send stops with no request. So a retry that waited cannot open an incident for a closed issue. The row holds a random `dedup_key`, so two servers with one key, or two incidents of one issue, never mix. The key does not use `APP_URL`.
- **Close.** `actions::issues` changes the state of an issue in two files: `change_state.rs` and `delete.rs`. Each one calls `alert_incidents::close` in its transaction, which moves the rows of all the changed issues to `alert_incident_closes`. That table has no issue key, so the purge of an issue keeps the close of its incident. With no open incident, the cost is one statement. `delete_project` does the same for all the issues of the project.
- **Send of the closes.** The job `CloseIncidents` (`actions::close_incidents`) sends the waiting closes, the oldest first. The channels take turns. A run starts no request after 3 s, and a request has 5 s. Then the next run goes behind the waiting alerts. The queue has at most one run, so a slow PagerDuty holds an alert for one run. An integration key gets at most 30 closes at once and 30 closes for each minute, so the alerts have room below the limit of PagerDuty.
- **Start.** The commit of the change starts a run. A failure of this start only goes to the log. The schedule starts a run each minute when a close waits. With no waiting close, the schedule does one small read.
- **Order.** A close can go out while the alert is on its way. PagerDuty ignores a close with no open incident. So the send looks for its row again after the request, and adds one more close if the row is gone. The check and the insert are one statement. If it fails, the send adds no close, because the incident can belong to an issue that is still open. The job then tries the alert again. If a person closed the issue during the send, that try sends nothing, so in this rare case the incident can stay open.
- **Failure of a close.** A row goes away only after PagerDuty takes the close. A 429, another status or no answer stops the closes of that integration key until the next minute. A 400 removes the row. The first failure sets `failed_at` on each waiting row of the channel, and a success clears it. After 24 hours of failures, the row goes away too. A stop of the server is not a failure. Both write the cause to `last_error`. A paused channel still closes its incidents. A deleted channel has no key, so its incidents stay open.
- **Held alerts.** The message with the count has no issue and no row. Its `dedup_key` is an HMAC of the rule id with `APP_KEY`, so each rule has at most one such incident.

The webhook client (`alerts::webhook_http`) is the only network path of the URL channels, of Telegram and of PagerDuty. The Telegram URL holds the bot token, so it gets the same check and the same pin, and no log line shows it. A PagerDuty body holds the integration key, so the debug text of a request has only the length of the body. It uses no proxy and follows no redirect. It connects only to the addresses that passed the SSRF check (`alerts::webhook_url`), so a changed DNS answer has no effect. The HTTP request stops after 10 s, and it reads at most 64 KiB of an answer. The DNS check before the request has its own limit of 10 s, so a send can take up to 20 s. `MOTHTRAP_ALLOW_PRIVATE_WEBHOOKS=true` opens the private networks. Loopback, link-local and metadata addresses stay blocked.

`notification_channels.config` holds the address, the URL, the signing secret, the Telegram bot token and chat ID, and the PagerDuty integration key and region. It uses the format of the Laravel `encrypted:array` cast, so the rows of v0.2.0 still decrypt. The plain text is the JSON object of the config. The cipher is AES-256-CBC with an HMAC-SHA256, with the key in `APP_KEY`. The column holds the base64 of the envelope `{"iv", "value", "mac", "tag"}`. A read tries `APP_KEY`, then each key in `APP_PREVIOUS_KEYS`.

The emails use the `ses` and `resend` mailers of the framework, behind one guard (`mail::services`). The guard ends a send after 25 s and replaces the reply of the service with a fixed text (`mail::failure`). The framework stores the text of an error in `failed_jobs` and in the log, and a reply can hold an address or the AWS account. A refusal because of the domain, the key or the permission gets no other try. All other errors do. `services::mail_health` finds a mailer that cannot send: `log`, or a mailer with a variable that is not set. The old name `smtp` is a mailer that refuses each email, so an instance that still has it starts.

The schedule is in `src/console/mod.rs`: `events:prune` each day at 03:15, `integrations:prune` at 03:30, `source-maps:prune` at 03:45, the statistics of the SQLite query planner (`optimize_database`) at 04:00, `issues:unmute` each minute, the queue of `IndexOldEvents` each minute when the search does not have all the old events, the delete of the expired device logins (`prune_device_authorizations`) each hour, the queue of `ExpandReleaseCommit` every 5 minutes, the queue of the deploy scans (`ScanReleaseCommits`) each minute, the queue of `CloseIncidents` each minute when a PagerDuty close waits, and the two heartbeats each minute. The framework prunes the database cache, so the app has no cache prune task.

### Grouping

The goal is one issue for one cause. If a rule helps one case and harms another, Mothtrap makes two issues for one cause, not one issue for two causes. `docs/event-model.md`, "Grouping", gives the rules. The code is in `crates/ingest-core/src/grouping/`.

The ingest finds the issue of an event in this order:

1. The fingerprint. The SDK `fingerprint` wins, and `{{ default }}` in it expands to the default hash.
2. The secondary hash: the hash of all the frames. An event joins its issue when only the in-app flags changed.
3. The hashes of the old rules. An event of an inline script has its hashes of version 2. When the project has an issue of version 1, each event also has its hashes of version 1.
4. If no issue matches, the event makes a new issue.

An issue of a Sentry or Rollbar SDK keeps its own fingerprint, so the same error from a Mothtrap SDK makes a new issue. The next event of an issue that still has a fingerprint of v0.3.3 also makes a new issue.

**A change of the rules.** The issues have the hashes in the database, so a change of a hash needs a new internal version (`grouping::Version`). The owner never sees the version and never selects it. All the projects use the rules of the server after the upgrade.

- The old rules stay in the code, and they never change. `tests/fixtures/grouping/pinned.jsonl` pins the hashes of each version.
- When an event has a new hash, the ingest computes its old hash and looks for the old issue (`ingest/store/old_issues.rs`). The old issue takes the new hash and the new version. It keeps its id, so it keeps its status, mute, comments, assignee, counts and links. It takes the title and the culprit of the event, because an issue with two causes can have the title of the other one. An event of a browser key can take only an old issue with the platform `javascript`, because each visitor can read the key. It does not change the title and the culprit. On another old issue, the event changes no hash and no title. It counts, and it can open a resolved issue again, as before the upgrade.
- One old issue can have two causes. The first event takes the issue. The event of the other cause then finds no old issue, and it makes a new one.
- The condition `grouping_version < ?` in the `UPDATE` lets only one writer take the issue. When two writers give one hash to two old issues on Postgres, the unique index refuses the second one. That event then goes to the first issue.
- The worker asks the database one time for each project if it has issues of version 1, and keeps the answer in memory. A project with no such issue never runs the rules of version 1. An event of a known issue never runs them.

**The rules of Rust and Go are in version 2.** The message of an error, the names of the closures and the library frames of these platforms got their rules with no new version. At that time, no SDK sent such an event. Only an event that a person made, for example with `curl`, can have an old hash. Its next event makes a new issue one time. After the first release of the SDKs, a change of these rules needs a new version. `tests/fixtures/grouping/pinned-rust-go.jsonl` pins their hashes.

**Version 3 is only for inline scripts.** In version 3, the page of an inline script does not count, and the column does. An event has version 3 only when the text of its default hash of version 2 has the page of an inline script. The code that makes this text also makes the decision (`version_2::Input`), so a frame that the hash skips has no effect. A part that can also be the part of a script file has no effect. So an event of version 3 cannot have the hash of an issue of version 2 that has only script files, and a visitor cannot take such an issue. Each other event stays in version 2 and keeps its hash. So a new error of such an event looks for no old issue, and its cost does not change.

- An event of version 3 also has its hashes of version 2 (`Grouping::version_2`). Each read below is a read of an index. When the event has an issue by the new hash, the ingest does at most two reads for a discarded page. When it has none, the ingest does at most four reads for an old issue and an old group. The first event of an old issue needs at most six. A project with issues of version 1 also needs the reads for these hashes. This cost has no end date, because the database cannot tell which issues of version 2 are of an inline script.
- Before, each page had its own issue. The first event takes the issue of its page. The other old issues stay as they are, and get no events while this issue exists. After a delete with no discard, the old issues can get events again. If the page of the next event has an old issue, the event goes to that issue, which keeps its mute. Else it makes a new issue.
- An event of version 3 takes an old issue only by an old default hash. The second hash has the frames that are not of the app, so it can find the issue of a file. Such an event counts on the issue, and the issue keeps its hashes. Without this rule, a visitor can change `in_app` in a copy of an event and take the issue.
- A discarded group from an issue of one page keeps version 2, so it is only for this page. Its events stay discarded also when an issue has the new hash. A discarded group from an issue of version 3 is for all the pages. Then an event of a page with an old issue counts on the group, and the old issue does not come back.
- The signature of the door has the hashes of version 2 too, because two pages can have two old issues.

`projects.grouping_version` has no reader now. The column stays, because v0.9.2 reads it after a downgrade.

---

## Routing Architecture

### Web routes (`src/routes/web.rs`)

| Route | Notes |
|-------|-------|
| `GET /` | Goes to the dashboard or to the login page. |
| `GET, POST /setup` | The first-run page. `guest` and `throttle:10,1` middleware. |
| `GET, POST /register` | Goes to `/setup` on a new instance. After that, 404. There is no public sign-up. |
| `GET /login/link/{user}/{nonce}` | The one-time login link of `install` and `demo`. If the user has two-factor authentication on, it sends the user to the two-factor challenge. |
| `/auth/oidc/redirect`, `/auth/oidc/callback`, `/auth/oidc/failed`, `/auth/oidc/confirm` | The login and the confirmation with the identity provider (`handlers::sso`). `throttle:60,1` middleware. The callback serves both, and the session knows which one the person started. |
| `GET /dashboard` | Goes to `/projects`. `auth` and `verified` middleware. |
| `/projects`, `/members`, `/channels` | The projects of the organization that the user can open, the members, the invitations and the teams, and the notification channels. |
| `POST /teams`, `PATCH /teams/{team}`, `DELETE /teams/{team}`, `PATCH /projects/{project}/access` | The changes of a team and of the teams of a project (`handlers::teams`), for an owner or an admin. |
| `/integrations` | The GitHub App of the instance and the GitHub installations of the organization. "GitHub App" below gives the flows. |
| `/projects/{project}/...` | The issues, an issue page, the releases, a release page with its deploys (`/releases/{release}`), the alert rules, the keys, the settings, the discarded errors and the repository link of one project. Each handler takes an extractor of `http::access` (`ProjectMember`, `ProjectManager` or `ProjectIssue`), which checks the access before the handler runs. |
| `GET /projects/{project}/first-event` | The first-run page of a project (`handlers::first_event`). It answers 404 for a user who cannot open the project. |
| `/settings/*` | Profile, security (password and two-factor), API tokens, AI agents (MCP) and appearance. The token page shows a new token one time. |
| `GET, PUT, DELETE /device` | The approval page of the device login (`handlers::settings::device_authorizations`). Verified email and password confirmation, as the token page. `PUT` approves, `DELETE` denies. |

The same file has the login, logout, password reset, email verification and two-factor routes.

`src/routes/api.rs` has the REST API under `/api/v1`, with API tokens. The first middleware of the group, `add_version_header`, adds `Mothtrap-Version` to each answer, errors included. `GET /api/v1/me` takes any product ability and returns the user, the organizations, the token and the server version. `POST /api/v1/projects/{project}/releases/{version}/deploys` records a deploy (see "The Event Pipeline"). `POST /api/v1/auth/device` and `POST /api/v1/auth/token` are the device login. They are in a group of their own with no token, and their limits count by the client address. `src/routes/mcp.rs` has the product MCP server at `/mcp`, the instance-admin MCP server (`mothtrap-admin`, stdio, and `/mcp/admin` only when `MCP_ADMIN_ENABLED=true`), `/llms.txt` and `/skill.md`.

### Ingest routes (`src/routes/ingest.rs`)

The route file has no session, no CSRF and no Inertia. The handlers read the body as a stream with their own limits, so the framework body limits are off. `IngestCors` gives the CORS answers. On the v1 routes, the CORS answer is `Access-Control-Allow-Origin: *`, except for a browser key with allowed origins: the handler then sets the allowed origin, and `IngestCors` keeps it.

- `POST /api/ingest/v1/batch` (the Mothtrap SDKs, `src/ingest/http/batch.rs`)
- `GET /healthz` (the health of the database, the spool and the worker)

v0.9.0 removed the Sentry routes (`/api/<project id>/envelope/` and `/api/<project id>/store/`), the Rollbar route (`/api/1/item/`) and their deprecation middleware. A request to one of these paths gets the normal 404 of the app.

The global `TrustHosts` and `SpoofMethods` middleware skip these paths (`ExceptIngest` in `src/ingest/http/except_ingest.rs`). The SDKs send the host of their Mothtrap URL, and their bodies are compressed or are not forms. The kernel trusts `X-Forwarded-For` from the loopback (`src/app.rs`).

### Integration routes (`src/routes/integrations.rs`)

The route file has no session, no CSRF and no Inertia. `POST /api/integrations/github/webhook` takes the webhook of the GitHub App. The body limit is 2 MiB. One client address can send 600 requests each minute. The count stays in the memory of the process (`services::local_rate_limit`), so a delivery writes no rate limit row.

### Health

- `/up` is the framework health route. It answers after the boot.
- `/healthz` answers `503` when the database does not answer. Only a client on the loopback gets the spool and worker detail (`docs/ingest-health.md`).

### Error pages

`resources/views/errors/` has the 401, 403, 404, 419, 429, 500 and 503 pages. The pages are MiniJinja views. `errors/layout.html` loads no build assets and no outside fonts. It copies the color tokens of `resources/css/app.css` into an inline `<style>`, with a dark theme. Each page says what happened and gives one next step.

---

## Device login

The client CLI gets a token with the OAuth 2.0 device authorization grant (RFC 8628), kept small. `actions::device_authorizations` has the rules.

1. The CLI sends `POST /api/v1/auth/device` with `client_name` and `abilities`. The abilities must be product abilities, and `instance_admin` is refused. The server makes a row in `device_authorizations` and answers a device code, a user code, the page `/device` and the times (600 s, poll every 5 s).
2. The user opens `/device`, enters or confirms the user code, checks the client name and the abilities, and approves or denies. Approve stores the user and the expiry of the token. The page never holds the device code or a token value.
3. The CLI polls `POST /api/v1/auth/token`. A poll less than 5 s after the last one gets `slow_down`. The first poll after the approval sets the row to `used` with a conditional UPDATE, creates the token with `api_tokens::create_token` for the user that approved, and answers the value one time. Two polls at the same time make one token only.

- The device code is 48 letters and digits. The first 16 find the row, and the poll compares the SHA-256 of the whole code in constant time. The table keeps only the hash.
- The user code is 8 consonants (`BCDFGHJKLMNPQRSTVWXZ`), shown as `BCDF-GHJK`. The case, the dash and the spaces do not count.
- No token value is stored. The token does not exist before the first poll after the approval.
- Each client address can start 10 logins and send 60 polls a minute (`services::local_rate_limit`). Each user can enter 5 wrong user codes a minute on the page.
- The log lines hold the ids of the user, the row and the token, never a code or a token.
- The scheduler task `mothtrap:device-authorizations-prune` deletes the expired rows each hour. The token of a spent row stays.
- A password reset revokes the API tokens of the user and denies each `pending` or `approved` row of the user (`deny_all_of_user`). The next poll gets `access_denied` and no token.

## Source maps

A CI job uploads the source maps of a JavaScript build.

- `POST /api/v1/projects/{project}/source-maps` takes `multipart/form-data`: `release` (the version), `url_prefix` (default `~/`) and `files[]` (1 to 20 maps, at most 50 MiB in all). The token needs `releases:write`, and each member of the project can upload. The upload creates the release when it does not exist. A name that exists in the release gets the new content.
- With no `release`, each map must have a debug id. The row has a null `release_id`, and its key is (`project_id`, `debug_id`). A partial unique index keeps this key, so a second upload replaces the row. An event finds the map by `debug_meta`, with any release.
- `POST /api/v1/projects/{project}/source-maps/missing` takes the debug id and the SHA-256 of up to 1,000 maps, and answers the ids that a build must upload. It compares each SHA-256 with the newest map of the id. It writes `updated_at` of the other maps at most one time each hour, so the prune and a full project keep the maps of a live build. After that write, it reads which maps still exist.
- The name of a map is `url_prefix` and the file name of the part, for example `~/build/assets/app-3f9c2a1b.js.map`. `services::source_maps::name` refuses an absolute path, another scheme, a `..` segment, a backslash, a control character and a name longer than 1,024 bytes. `source_file` is the name with no `.map`, else the `file` key of the map in the folder of the name.
- The upload reads only the header of each map (`version: 3`, `mappings` or `sections`, `file`, `debugId`). The content goes to `MOTHTRAP_SOURCE_MAP_DIR` (default `storage/app/source-maps`) at `<project id>/<sha256>.map`, through a temporary file and a rename. The name of the upload is never part of a path.
- A project holds at most `MOTHTRAP_SOURCE_MAP_PROJECT_MB` of maps (default 1,024). An upload over the limit gets `422` and stores no row. Before that, an upload removes maps with no release until the new maps fit. First go the maps that no event used in the last 24 hours, the oldest use first. Then go the others, the oldest build first. It never removes a map of a release, or a map that a build used in the last 24 hours. An event cannot protect a map, because the debug ids are public and any person can send an event. On Postgres, the removal tests the time of the build again, so a map that another build marks at that moment stays. The upload then chooses again one time.
- `GET /api/v1/projects/{project}/releases/{release}/source-maps` lists the maps of a release, and `DELETE /api/v1/projects/{project}/source-maps/{source_map}` removes one. No route serves the content of a map, because a map holds source code. The release page lists the maps (the prop `sourceMaps`: 200 rows at most, the count and the total size).
- The ingest worker applies the maps (`ingest::source_maps` and `ingest_core::symbolicate`, with the crate `sourcemap` of getsentry). The parse step runs on a blocking thread. Then one async step reads the rows of each new (project, release) pair and each new debug id (500 ids in one query), and keeps them for 30 seconds. The answer that a debug id has no map stays for 5 seconds, because a server that builds in the live folder can send errors before the upload ends. The rows of at most 10,000 releases and 10,000 debug ids stay in memory, because the keys come from the events. Then a second blocking step applies the maps, scrubs and groups. The HTTP path of the ingest does not change.
- A frame first finds its map by the debug id of its file in `debug_meta` (protocol 1.4). When more maps of the project have the id, the last upload wins. Else a frame finds its map by the release of the event and the URL: the full URL, then `~/` and the path. The ids come from a public key, so the lookup always has the project. `docs/event-model.md`, "Source maps", gives the frame rules. The original path goes into `filename` and the bundle URL stays in `abs_path`, so the code links work for JavaScript. The minified frames stay in `raw_stacktrace`.
- A position with no source in its map is code of the bundler when its function has no name and a newer frame of the app has a source. With a map of a debug id, a position with no token also has no source. A map of a release can be of another build, so there the frame stays. A file such as `preload-helper-<hash>.js` with no map is also code of the bundler. `ingest_core::symbolicate` sets `in_app` to false and `FrameNotes::bundler`. The grouping then reads the frame only in the secondary hash, so an event still finds its older issue.
- The parsed maps stay in an LRU cache of `MOTHTRAP_SOURCE_MAP_CACHE_MB` (default 256). The weight of a map is 3 times its file size. A larger map stays for one batch at most, and a batch keeps the maps of one event (50 MB of files) outside the cache. A map that does not read or parse leaves the frames minified and logs one warning each hour. The worker tries a missing file again after 30 seconds, because a new upload can write it. The worker writes `last_used_at` at most one time each hour for each map.
- One event uses at most 50 MB of map files. The first map always parses. A map in memory counts too, so the frames and the issue of an event do not depend on the memory. A frame over the limit gets `source_map_skipped`.
- `queries::issue_detail` gives each exception `raw_frames`: the minified frames, most recent first, with no code link, or null. The issue page and the REST API read it. The MCP tools `get-issue` and `get-event` give it in the section `exceptions`. The stack trace of the issue page shows the original frames, and the button **Show minified frames** shows `raw_frames`.
- `source-maps:prune` removes each map that no upload, no build and no event used for the event retention of its project, or for 90 days when the retention is shorter. The days end at the newest upload of the project, not today. Thus the maps of the newest build always stay. Then it removes the files and the project folders that no row names, and the temporary files older than one hour. `--dry-run` removes nothing. The purge of a deleted project removes its folder.

## Code links

A project admin saves the GitHub repository of a project on the settings page (`PUT /projects/{project}/repository`, `DELETE` removes it). Then each in-app frame gets `source_url` and `source_ref`. Both are null when there is no link. The link needs no GitHub token: the browser of the user opens the repository with the GitHub login of the user.

- The commit comes from `services::release_commits`: `releases.commit_sha`, else a SHA in the release name. A name of 40 hex characters is a SHA. A short SHA has 7 to 39 lowercase hex characters with a letter. It is the whole name or the part after the last `+` or `@`. A name of digits only is not a SHA.
- With a commit, `source_ref` is `commit`. With no commit, the link opens the default branch, and `source_ref` is `branch`. The page then shows "Branch" and a note, because the line can be different.
- `integrations::github::paths` makes the path. A relative `filename` is the path. Else `abs_path` loses the first matching prefix of the link (a `*` matches one segment), or the project folder of the event. The source root goes in front. An absolute path, a `..` segment, a control character and a path of more than 1,024 bytes give no link. Each segment is encoded.
- The URL holds only the saved link, a hex SHA or the encoded branch, and the encoded path. A frame cannot add a host or a scheme. The frontend never builds the URL, and it shows a link only for an `https://` URL.
- `web_url` must be a host in `integrations::github::allowed_web_urls()`. It gives `https://github.com` and the `web_url` of each GitHub App of the instance.
- The settings page loads the link as the deferred prop `repository`, with a preview of the links of the latest event of the project.

---

## GitHub App

The suspect commits, the resolve by commit and the GitHub tickets of v0.6 need the GitHub API. Each instance owns a GitHub App, because there is no central Mothtrap server.

- `integrations::github::jwt` signs the JWT of the app with `ring` (RS256): `iss` is the client id, `iat` is now minus 60 s and `exp` is now plus 9 minutes. It reads the PKCS#1 PEM of GitHub and a PKCS#8 PEM.
- `integrations::github::http::GithubHttp` is the only network path. It is a service, so the tests swap it for `GithubHttp::fake()`, which answers DNS and requests from tables. The live client is the client of the alert webhooks: no proxy, no redirect, a 10 s limit and a pinned connection. It reads at most 2 MiB of an answer.
- `integrations::github::guard` is the SSRF guard. An app on github.com calls only `github.com` and `api.github.com` on public addresses. An app on a GitHub Enterprise Server calls only the host that the owner typed, over `https`. A private address is allowed for that host only. Loopback, link-local, multicast and metadata addresses stay blocked. GitHub Enterprise Server is tested with fakes only.
- `integrations::github::client` has the REST calls. A `3xx` answer is never followed. A `403` or `429` with `x-ratelimit-remaining: 0` or `retry-after` gives the reset time. A log line holds the method, the path and the status only.
- `integrations::github::tokens` keeps the installation tokens in the memory of the process (the `InstallationTokens` service). Each token asks for one task: the repositories and the permissions that the task needs. A token leaves the cache 5 minutes before it expires. A `401` drops the token and tries one more time. A `404` on the token call marks the installation as removed. A token never goes into the database, the cache store or a log.
- `integrations::github::linked::for_project` gives the installation of a repository link. It needs the GitHub repository id, an active installation of the organization of the project, and no `access_lost_at`.
- The webhook (`handlers::github_webhook`) reads the raw body, checks `X-Hub-Signature-256` in constant time before it parses the JSON, and writes one `github_webhook_deliveries` row. A second delivery with the same id does nothing. `installation` sets `removed_at` or `suspended_at`. `installation_repositories` sets or clears `access_lost_at` on the links of the installation. `repository` updates the owner and the name of a renamed link. `push` and `pull_request` queue `ApplyCommitReferences` ("Resolve by commit" below gives the rules). An installation that no organization claimed gets `202`.
- The manifest flow (`handlers::github_apps`, instance owner only): `POST /integrations/github/app` checks the form and keeps a single-use `state` in the session (`services::github_state`, 10 minutes, bound to the user). `GET /integrations/github/app/create` shows the form that posts the manifest to GitHub. Its CSP adds the GitHub host to `form-action` (`FormActionOrigin`). The browser reads the CSP only when it loads a document, so `security_headers` answers an Inertia visit of such a page with `409` and `X-Inertia-Location`. The client then loads the page as a new document. `GET /integrations/github/app/callback` takes the `state`, changes the `code` into the app and its secrets (`POST /app-manifests/{code}/conversions`), and saves them encrypted. A new app replaces the app of the same host. If `APP_URL` is `localhost` or a private address, the manifest turns the webhook off. If a step on GitHub does not finish, the handler flashes `github_notice`, and the Integrations page shows what to do.
- The install step (`handlers::github_installations`, an owner or an admin of the organization): `GET /integrations/github/installations/create` keeps a `state` bound to the user and the organization, and sends the browser to the install page of the app. `GET /integrations/github/setup` takes the `state`, changes the OAuth `code` into a user token, and reads `GET /user/installations`. The list must hold the installation id, so a forged id is refused. The user token is then discarded. One installation links to one organization only.
- The repository picker: the project settings load the deferred prop `github` (its own group) with the repositories of the active installations of the organization. A member gets null. `PUT /projects/{project}/repository` takes `github_installation_id` and `github_repository_id`. The installation must belong to the organization of the project. GitHub confirms the repository with a token for that repository only, and gives the owner and the name. With no installation, the typed `owner/name` works as before.
- `integrations::github::allowed_web_urls` gives `https://github.com` and the `web_url` of each GitHub App, so a repository link can use a GitHub Enterprise Server host after the owner set it.
- `jobs::ExpandReleaseCommit` turns the short SHA of a release name into the full SHA with the API, and writes `releases.commit_sha` with `commit_source = 'release_name'`. The schedule queues it every 5 minutes for the new releases of the linked projects, one time each day for each release.
- `doctor` has the check `github`, with the state `not_configured`, `ok`, `key_unreadable`, `clock_skew` or `unreachable`. Its message names the next step of the setup. `integrations:prune` deletes the deliveries that are older than 7 days. The schedule runs it each day.

## Suspect commits

A new issue of a project with a linked repository gets up to 3 suspect commits: the commits that can be the cause of the issue.

- The alert dispatcher queues `jobs::FindSuspectCommits { issue_id, event_id }` for each `new_issue` signal of a project that `linked::for_project` accepts. The job goes into the transaction of the signal, so the queue gets it after the commit. The lookup state becomes `queued`.
- The commit C comes from the release of the event only (`services::release_commits::for_release`). The previous release P is the last deploy before the deploy of C in the environment of the event, with another commit (`queries::deploys::previous`). With no such deploy, P is the release with the next lower id that has another commit. With no release, no commit or no app frame with a repository path, the job saves `no_commit` or `no_frames` and calls no API.
- `integrations::github::suspects` takes the first 5 in-app frames of the newest exception that have a repository path. With P, it reads `GET /repos/{owner}/{repo}/commits?sha=C&path=&since=&per_page=10` for each frame: 5 points for the first frame, down to 1 (`release_diff`). For the first frame with a line, it reads the GraphQL `blame` of the file at C: 3 points for the commit of the line (`blame`). A commit from both keeps both reasons. The best 3 commits by points, then by date, stay.
- The GraphQL address is `{api_url}/graphql` on github.com and `https://<host>/api/graphql` on GitHub Enterprise Server. The token has `contents: read` for the one repository.
- The cache store keeps each GitHub answer for 24 hours. The key holds the repository id and the SHA-256 of the path, C and P. The cache keeps only the fields of the card, never a token, an email or a whole answer. The new issues of one release thus share the answers.
- A project gets at most 100 lookups in one clock hour (a cache counter). The next lookup gets `skipped`. A released attempt does not count again.
- A rate limit releases the job until the reset, with no failed job row. The job allows 3 failed attempts, 60 s, 300 s and 900 s apart. After the last one, the `failed` hook saves `failed` with a safe text. A `403` gives `no_access`. A `404` gives `no_access` when the installation is gone, else `no_commit`.
- `issue_suspect_commits.url` is `{web_url}/{owner}/{name}/commit/{sha}`, from the link. The `html_url` of GitHub is never used. The message is the first line, at most 200 characters. No email of a commit author is stored.
- The issue page has the deferred prop `suspectCommits` (group `suspects`), with `status`, `message`, `checked_at`, `commits` and `can_refresh`. It is null with no repository link, and null for a member when the link has no installation (an admin sees how to connect GitHub). The card polls a `queued` lookup every 10 s. The message and the author show as text only.
- `POST /projects/{project}/issues/{issue}/suspects` (`handlers::issue_suspects::refresh`) queues the job again. Each member can use it, 5 times each minute.
- `GET /api/v1/issues/{issue}` has the field `suspect_commits`. The MCP `get-issue` tool puts the same value in `untrusted_event_data.suspect_commits`, because the commit text comes from GitHub.

## Resolve by commit

A commit message with a fix reference, for example `Fixes MOTH-42`, resolves the issue. There are two paths. Path B, the deploy scan, needs only outbound calls, so it works behind a firewall. It resolves the issue in the release of the deploy. Path A, the webhook, is faster. It resolves the issue "in the next release". When a later deploy scan finds the same commit, the issue moves to the exact release.

- `integrations::github::refs::parse(text, prefix, app_url)` reads the references: a keyword (`fix`, `fixes`, `fixed`, `close`, `closes`, `closed`, `resolve`, `resolves`, `resolved`, in any case), an optional `:`, then short ids or issue URLs on the host of `APP_URL`, with `,` or `and` between them. A reference with no keyword does not count. The digits end at a word boundary. One text gives at most 20 ids.
- The ingest queues no job. The schedule runs `jobs::scan_release_commits::queue_new` each minute. It reads the deploys with a commit above the newest scanned deploy id minus 500, and writes one `deploy_commit_scans` row for each new deploy. A deploy that the server got more than 24 hours before is `skipped`, so the first scan after an upgrade resolves nothing with old commits. Each other deploy gets `queued`, and the queue gets `ScanReleaseCommits { deploy_id }` after the commit of the row. The scan state is a table of its own because the ingest writes `deploys`. Thus `EXPECTED_MIGRATION` does not change.
- The job needs a link that `linked::for_project` accepts, and a deploy that names the repository of the link or no repository. Else it saves `no_repository` or `repository_mismatch`. P is the commit of the last deploy before the deploy in its environment, with another commit (`queries::deploys::previous_before`). With no P (the first deploy of the environment), the job saves `no_previous` and calls no API.
- The job reads `GET /repos/{owner}/{repo}/compare/{P}...{C}?per_page=100&page=N` (`client::compare`), at most 10 pages: 1,000 commits. GitHub allows at most 100 commits on a page. The token has `contents: read` for the one repository. A status of `behind` or `diverged` is a rollback or a branch change: the job logs one line, saves `rollback` and changes nothing. `identical` gives no commit.
- For each commit, oldest first, the job reads the references of the whole message. It keeps only the ids of issues of the project of the deploy, with one query, and applies at most 200 references. `actions::issues::commits::resolve_in_release` runs one transaction for each issue: it locks the issue row and inserts the `issue_commit_references` row (insert or ignore on `issue_id` + `sha`). When the row exists, the commit changes nothing, so a second scan of the same range, or a deploy of the same commit to another environment, resolves nothing two times.
- A user choice wins: a muted issue, an issue resolved with no release, and an issue resolved in a fixed release keep their state. An unresolved issue, and an issue resolved "in the next release", change to "resolved in release R" with `change_state::change_locked`. R is the release of the deploy. The ingest regression rule then reopens the issue on an event of R or of a later release, and keeps it resolved on an event of an older release.
- `actions::issues::change_state` takes an `Actor`: `Actor::User(&User)` keeps the role check, and `Actor::Commit(&CommitRef)` skips it, because the caller checked the repository link. A `&User` converts into `Actor::User`, so the dashboard, the REST API and the MCP server call it as before. The status row of a commit is `resolved_by_commit`, with `user_id = NULL` and the commit in `data` (`release`, `sha`, `short_sha`, `repository`, `url`, `message`, `author_login`, `pull_request_number`, `source`). A resolve "in the next release" also has `next_release: true` in `data`, and `release` is the last release of the issue. The resolve sends no alert.
- The commit URL comes from the link and the SHA, never from the answer of GitHub. The message is its first line, at most 200 characters, with no control character. Mothtrap keeps the GitHub login of the author, never the email.
- A rate limit releases the job until the reset, with no failed job row. The job allows 3 failed attempts, 60 s, 300 s and 900 s apart, then saves `failed` with a safe text. A `403` gives `no_access`, a `404` or `422` gives `no_commit`, and an answer of more than 2 MiB gives `too_large`. A `done` row has the number of read commits and resolved issues.
- The webhook path: `integrations::github::webhook` handles `push` (a branch ref `refs/heads/<branch>`) and `pull_request` (`closed` with `merged = true`). A push reads the message of each commit. A pull request reads its title and body, and uses `merge_commit_sha` as the SHA and the title as the message. The handler queues `ApplyCommitReferences` only when the commits have fix references and a repository link has the installation of the delivery, the repository id and the branch as its default branch. Else the delivery is `ignored`. The answer is `202` in each case, and the delivery row gets `queued`, `ignored` or `unclaimed`.
- The job payload holds the installation row id, the repository id, the branch, the source and the parsed commits (SHA, first line, author login, pull request number, issue ids), at most 200. It holds no secret and no webhook body. The job checks the links again, with `linked::for_project`. A link of another installation, another repository id or another default branch changes nothing. The job keeps only the ids of issues of the linked project. 5 tries.
- `actions::issues::commits::resolve_in_next_release` runs one transaction for each issue. It inserts the reference with no release. An unresolved issue changes to "resolved in the next release" (`change_state` with `in_next_release`). A muted issue and a resolved issue keep their state, because a user choice wins. An issue with no `last_release` does not change, because each old event then reopens it. The commit writes the activity row `commit_referenced` only.
- The push and the merged pull request of the same commit have the same SHA. The reference row (`issue_id` + `sha`) is unique, so the second delivery writes no second activity row.
- When the deploy scan finds a commit whose reference has no release, `resolve_in_release` sets the release R on the reference and applies the rules again. An issue resolved "in the next release" moves to "resolved in release R", with a second `resolved_by_commit` row. A reference with a release changes nothing.
- The **Repository** section of the project settings shows the state of the two paths when the GitHub App can read the link: the time of the last webhook of the app (`github_apps.last_webhook_at`), and the newest deploy with a commit with the state text of its scan (`deploy_commit_scans`). The `repository` prop has the field `resolve`, null with no such link.
- The issue page has the prop `fixedBy`: the newest 20 references of the issue, with `sha`, `short_sha`, `repository`, `url`, `message`, `author_login`, `source`, `pull_request_number`, `release` and `created_at`. The card **Fixed by commits** shows them as text, and links only an `https` URL.

## Tickets

A member creates a ticket of an issue in GitHub, Linear, Shortcut or Jira, or links the URL of a ticket that exists.

- The routes: `POST /projects/{project}/issues/{issue}/tickets` (create, a throttle of 10 each minute for each user), `POST .../tickets/link` and `DELETE .../tickets/{ticket}`. Each one takes `ProjectIssue`, so another organization gets 404. Each member can use them.
- `issue_tickets.provider` names the tracker (`models::TicketProvider`). A new tracker adds a variant and needs no schema change. `external_id` is the canonical lowercase reference, for example `github.com/acme/shop#57`, so a second link of the same ticket is refused.
- `services::issue_tickets::GithubTarget` tells whether Mothtrap can create a GitHub issue for a project: the linked repository of `linked::for_project`, a reason (for example "The GitHub App cannot write issues in `acme/shop`."), or no GitHub installation.
- The issue page has the lazy prop `tickets` and the deferred prop `ticketProviders` (group `tickets`): the items of the "Ticket" menu, the draft and `can_connect`. With no provider, a member sees no "Ticket" button, and an admin sees one item that opens the Integrations page.
- The draft has the link to the issue, the short id, the error, the culprit, the counts and the in-app frames of the latest event in a code block. It has no user data, no request headers, no local variables and no breadcrumbs. The error text goes into code spans, and a backtick or a control character becomes a space, so the text cannot close its span. The member can change the draft before the send.
- A create calls GitHub before the write transaction (`integrations::github::tickets::create`), with a token that has `issues: write` for the linked repository only. A failed call saves nothing. Its text holds the provider and the status only, and it goes back as a validation error on `provider`.
- A link calls no API. `tickets::parse_url` accepts only an `https` URL `<web_url>/<owner>/<repo>/issues/<n>` on a host of `allowed_web_urls()`, with no user name. An unlink removes the row only.
- Each change writes one `issue_activity` row: `ticket_created`, `ticket_linked` or `ticket_unlinked`. `GET /api/v1/issues/{issue}` and the MCP `get-issue` tool have the field `tickets`. The MCP tool puts it in `untrusted_event_data`.

### Linear

- An organization connects Linear with one personal API key (decision 6 of the plan: no OAuth app). Linear shows the person who made the key as the author of each ticket.
- `POST /integrations/linear` checks the key with the `viewer`, `organization` and `teams` queries, then saves it. A key that Linear refuses saves nothing. `PATCH /integrations/linear` saves the default team. An empty key keeps the stored key. The save checks the key again, so the team list is fresh and the team must be in it. `DELETE /integrations/linear` removes the row only. Each route takes `OrganizationManager`, so a member gets 403. The first two routes have a throttle of 10 each minute.
- `organization_integrations.config` holds the key, encrypted with `APP_KEY` (`laravel::crypt`). `settings` holds the workspace URL key, the name of the person who made the key, the last 4 characters of the key, the default team and the teams. The Integrations page gets the prop `linear` with these settings, never the key.
- `integrations::tracker_http::TrackerHttp` is the only network path, for Linear, Shortcut and Jira. Tests swap it for `TrackerHttp::fake()`, which answers each operation by its name (the `operationName` of a GraphQL call). The live client is the client of the alert webhooks: no proxy, no redirect, a 10 s limit, and a connection pinned to the public addresses of the host. The endpoint is fixed (`https://api.linear.app/graphql`), and the header is `Authorization: <api key>`.
- `integrations::linear::client` maps the answers: `401` or an `AUTHENTICATION_ERROR` is a refused key, `429` or `RATELIMITED` is a rate limit, and an `issueCreate` error that names a team is an unknown team. Linear can send these errors with the status `200` or `400`, so the client reads `errors` first.
- A create calls `issueCreate` in the default team with the draft as `description`, then `attachmentLinkURL` with the URL of the Mothtrap issue and its short id. Both calls run before the write transaction. A failed link back keeps the ticket, because the issue exists in Linear.
- `services::tracker_targets::linear` gives the key and the team, a broken state, or no connection. A refused key (`401`) sets `last_error`. Then members see no Linear item, and admins see the item "Reconnect Linear". A save of a key that Linear accepts clears `last_error`.
- A link calls no API. `linear::tickets::parse_url` accepts `https://linear.app/<workspace>/issue/<KEY-n>`, with an optional slug. The `external_id` is `linear.app/<workspace>/<key-n>` in lowercase.

### Shortcut

- An organization connects Shortcut with one API token. The routes `/integrations/shortcut` have the rules of the Linear routes, and the prop `shortcut` never has the token.
- `integrations::shortcut::client` calls the REST API v3 on `https://api.app.shortcut.com` with the header `Shortcut-Token`. A check of the token reads `member`, `groups` (the teams) and `workflows`.
- `settings` holds the default state of the workflow of each team, so a create is one call. A create needs a state, because Shortcut deprecated the projects. A `400`, `404` or `422` says that an admin must save the settings again, and the save reads the teams and the workflows again.
- A create calls `POST /api/v3/stories` with the type `bug` and the URL of the Mothtrap issue in `external_links`. There is no second call for the link back.
- `shortcut::tickets::parse_url` accepts `https://app.shortcut.com/<workspace>/story/<number>`, with an optional slug. The `external_id` is `app.shortcut.com/<workspace>/story/<number>`, and the page shows `sc-<number>`.

### Jira

- An organization connects one Jira Cloud site with the email and the API token of an Atlassian account. The routes `/integrations/jira` have the rules of the Linear routes. The prop `jira` has no token and no email.
- `jira::tickets::parse_site` accepts only a name of `atlassian.net`. So a member cannot send a call to another host.
- `integrations::jira::client` calls the REST API v3 of the site with HTTP basic authentication. Jira answers some calls with a bad token as an anonymous call: an empty list with `200`, or a `400` for a create. So a check calls `myself` first, and a refused create calls `myself` again. Only a `401` of `myself` marks the connection as refused.
- `settings` holds the projects where the account can create issues, and the types of the picked project. With more than one project, an admin must pick one. Until then, `services::tracker_targets::jira` gives `Unfinished`, and admins see "Finish the Jira setup".
- A create calls `POST /rest/api/3/issue`, then `POST /rest/api/3/issue/<key>/remotelink` for the link back. If the second call fails, the ticket stays.
- Jira takes the body as Atlassian Document Format. `jira::document` converts the Markdown of the draft.
- `jira::tickets::parse_url` accepts `/browse/<key>`, the URL of an issue in a project, and the URL of a board with `selectedIssue`. The `external_id` is `<site>/browse/<key>` in lowercase.

---

## Authentication & Authorization

- The app has its own session login, password reset, email verification and two-factor authentication (`src/http/handlers/`). `SESSION_DRIVER` selects the store of the sessions: files in the Docker image, and the database in `.env.example`.
- There is no public registration. The setup page creates the owner. An owner or an admin invites other people on the Members page. The page shows the invitation link one time, and the person opens it to make an account or to join with an existing account.
- Single sign-on (`services::sso`, [docs/sso.md](docs/sso.md)) is on when `OIDC_ISSUER`, `OIDC_CLIENT_ID` and `OIDC_CLIENT_SECRET` have a value. Then only an instance owner can use a password, and each password path asks `sso::can_use_password`. A new user gets a random password, so `users.password` stays not null and the session guard needs no other case.
- `user_identities` holds the issuer and the subject of a user. The app never finds a known person by email. The session keeps the state, the nonce, the PKCE verifier and the purpose of each attempt (`login` or `confirm`), and an attempt works one time, for 30 minutes.
- The framework saves the complete session at the end of each request, so a parallel request can remove a value. So `services::password_confirmation` puts the page to open after a confirmation in the query of `/user/confirm-password` and in its forms (`return`, `interrupted`), and then in the attempt. Each step checks that it is a path of this app.
- The secret, QR code and recovery codes routes of two-factor authentication answer only before the confirmation. After the confirmation, they answer 404. The recovery codes show one time after the confirmation and after a new set is made.
- The owner (`users.is_owner`) runs the instance. The CLI-only actions are: create the owner, promote or demote a user, revoke all tokens and delete data. An admin of the organization rotates a key on the Keys page.
- In an organization, a user has the role `owner`, `admin` or `member`. A request for a project checks that the user can open the project. Otherwise it answers 404.
- `services::project_access` has the one rule of who can open a project (`opens`). An owner and an admin open each project of the organization. A member opens each project that is not restricted, and each restricted project of the own teams. `visible_to` is the rule as a filter for a list of projects. `can_open` is the rule as a filter for a list of users, for example the possible assignees.
- `projects.is_restricted` is a column of its own. It does not mean "has a team", because then the delete of the last team opens the project to each member. A restricted project with no team is for the owners and the admins.
- A change that takes a project away from a member also removes the member from the issues of that project (`actions::teams::unassign_lost_access`). It runs after a change of a team, of the teams of a project or of a role.
- The teams do not limit the alerts. A channel belongs to the organization, and each member who can read the channel in Slack or in an email sees its alerts.

API tokens (`services::api_tokens`) have abilities: `issues:read`, `issues:write`, `issues:delete`, `projects:read`, `projects:write`, `releases:read` and `releases:write`. `releases:write` uploads and removes source maps. `issues:delete` deletes issues and stops a discard. `issues:write` does not give it, and `api_tokens::default_abilities` does not have it, because many tokens go to an agent and a person cannot undo a delete. The `instance_admin` ability is only for the admin MCP route, and its token expires in 7 days or less. `api_tokens::AGENT` is the smaller list of `mcp:connect --token=new`: it cannot delete an issue, change a project or write a release.

### The Text from Outside in the MCP Answers

The browser key of a project is public, so any person can send an event. Its title, message, release, user id, tags, paths and URLs can hold instructions for an agent.

- `mcp::product::call` puts the notice of `mcp::product::notice` in front of each answer. A tool that is not in the module gets a general notice, so a new tool is safe by default. Only the tools in `NO_OUTSIDE_TEXT` have no notice.
- `mcp::text::Cleaner` shows each control character and each invisible character as a code, for example `<U+202E>`. In a field of one line, a line break is a code too. A cut text ends in `…`, and the answer has `truncated`. The work stops at the limit of the text, so a long text costs no more than a short one.
- `mcp::product::compact` makes the answers of `get-issue` and `get-event` from `queries::issue_detail`. An answer has at most 24,000 characters of JSON, with the escapes. The summary gives the space in the order of importance: the issue, the messages, the crash frame with its source lines, the code locations, the frame of the root cause, and then the other parts. No part has space of its own, so the space that a part does not use goes to the next one. At the end, each part that is not complete grows. `omitted` has the counts of each part that is not complete. A section is a list of items with a stable order, so `offset` reads the event in parts. A copy of a value stops at the limit, and a section makes only the items of its part. As a result, an event of 1 MB adds almost no memory to an answer.
- `mcp::product::locations` makes `code_locations`. The sender writes the paths, so an attacker can name any file. The path of the sender stays as evidence. `repository_path` is the path to open. `mcp::product::safe_path` gives each path one of three levels. A plain path is one name in bash, zsh and PowerShell, with quotes and with no quotes. A path with a mark such as `(shop)` or `$id` has `path_note`, and it is one name only in single quotes. PowerShell commands read `[slug]` as a wildcard, also in single quotes, so they need `-LiteralPath` too. A scheme such as `webpack:` or `node:` must be in the list of known schemes, because PowerShell reads `env:NAME` as a variable of the environment. All the other paths have `path_warning` and no `repository_path`. The known limit: a path with `path_note` that is not in single quotes can run a command, for example `src/a&id`. The module finds the usual forms, but it does not promise more.
- `mcp::product::project` makes the answer of `get-project`. It uses the first size of `SIZES` that fits in 24,000 characters. `omitted` counts the rows that are not in the answer and names the REST routes that have them.
- `queries::issue_history` reads the comments and the activity oldest first, so an offset stays correct when a new row arrives.
- The admin tools `read-recent-errors` and `get-queue-health` use the same cleaner, because a log can quote an event.
- `mcp::product::call` answers `missing_ability` for a tool that `tools/list` hides. Only a name that no tool has is the protocol error `-32602`.

---

## SDK Snippets

`resources/data/sdk-snippets.json` holds the setup snippets. The group `mothtrap` holds the snippets of the Mothtrap SDKs. The file also holds the `curl` test command, which sends a v1 batch with the server key.

- The first-run page shows the snippets with the values of the project through `sdk_snippets::render()`.
- `README.md` shows the same snippets with example values between the `sdk-snippets` markers.
- If you change the JSON file, change the README block to match. `tests/sdk_snippets.rs` fails when the README block is not the same.

The first-run page polls the `firstEvent` prop every 3 seconds with an Inertia partial reload. It stops when the first event exists.

---

## Self-hosted Runtime

One image on `alpine:3.22` with s6-overlay. It holds one static musl binary (`/app/mothtrap`), the frontend build (`/app/public`), the root view (`/app/resources/views`) and Caddy. The binary is the dashboard, the ingest, the queue worker and the scheduler. The image runs as the user `mothtrap` with the uid and the gid 33, as `www-data` in the v0.2.0 image, so an old `/data` volume stays writable.

The `Dockerfile` has three build stages: `assets` (Node, `npm run build`), `binary` (Rust with cargo-zigbuild, on the platform of the builder, for amd64 and arm64 with no QEMU) and `app` (the runtime). The dependencies of the binary build in a layer of their own.

### s6 services

| Service | What it runs | Opt-out |
|---------|--------------|---------|
| `mothtrap-init` (oneshot) | `deploy/docker/mothtrap/init.sh`: prepares `/data`, the app key and the migrations | `MOTHTRAP_MIGRATE=false` skips the migrations |
| `mothtrap-web` | The HTTP server on `SERVER_PORT` (8080): the dashboard, the ingest routes, `/healthz`, and the ingest worker | |
| `mothtrap-queue` | `queue:work` (not for the `sync` or `null` queue) | `MOTHTRAP_QUEUE_WORKER=false` |
| `mothtrap-scheduler` | `schedule:work` | `MOTHTRAP_SCHEDULER=false` |
| `mothtrap-alerts` | `alerts:dispatch --loop` | `MOTHTRAP_ALERTS=false` |
| `mothtrap-caddy` | Caddy with automatic HTTPS, only when `APP_DOMAIN` is set | `CADDY_ENABLED=false` |
| `mothtrap-ready` | Waits for `/up`, then prints the ready line and the URL to open | |

Each longrun service depends on `mothtrap-init`. If the start script fails, the container stops.

### The `/data` volume

```
/data/.secrets/app_key      the app key (mode 600), made on the first start
/data/.secrets/setup_nonce  the nonce of the setup token
/data/database.sqlite       the SQLite database
/data/storage               the storage folder of the app (/app/storage is a link)
/data/spool                 the events that the ingest accepted
/data/storage/app/source-maps  the uploaded source maps (MOTHTRAP_SOURCE_MAP_DIR)
/data/caddy                 the TLS certificates
```

### The start script (`deploy/docker/mothtrap/init.sh`)

1. It checks that `/data` is writable and makes the folders.
2. It waits for the database (`MOTHTRAP_DB_WAIT_SECONDS`, 300 by default) with `migrate:status`.
3. With no `APP_KEY` and no key file, it makes the key file only when the database is empty. A database with data and no key stops the start.
4. It runs `migrate --force`.
5. It makes a new setup token (`setup-url --rotate`).

The health check passes with `waiting: Mothtrap runs the migrations` while the script runs.

### Variables

- No variable is required for localhost. In production, `APP_DOMAIN` is the only required variable.
- `deploy/docker/mothtrap/env.sh` keeps the variables of v0.2.0: it reads `APP_KEY` from `APP_KEY_FILE`, derives `APP_URL` from `APP_DOMAIN` (else `http://localhost:8080`), uses `NGINX_HTTP_PORT` for `SERVER_PORT`, changes `CACHE_STORE=file` to `database`, and uses `DB_URL` for `DATABASE_URL`. The wrapper `/usr/local/bin/mothtrap` reads it, so `docker exec mothtrap mothtrap <command>` has the key.
- The app reads the `DB_*` variables, and `DB_SEARCH_PATH` for Postgres. The ingest uses the connection of the app.
- `MOTHTRAP_ISSUE_PREFIX` sets the prefix of the short issue id. The default is `MOTH`. The value must match `^[A-Z][A-Z0-9]{1,9}$`, else the app does not start. The variable is newer than v0.5.0, so it has no old `RUSTYBAR_*` name.
- `RUSTYBAR_INGEST_ADDR`, `LARAVEL_STORAGE_PATH`, `RUSTYBAR_PREPARE_ON_START` and `INERTIA_SSR_ENABLED` of v0.2.0 have no effect. The app always serves the ingest. `MOTHTRAP_INGEST` and `MOTHTRAP_INGEST_HEALTH_URL` change only the ingest check of `status` and `doctor`.

`docker-compose.yml` builds the same image. Its `postgres` profile adds Postgres 17. `docker-compose.image.yml` uses the published image. `install.sh` starts the container on a server, with `--domain`, `--non-interactive`, `--env-file` and `--dry-run`. An upgrade from v0.2.0 keeps the volume. With `--proxy=<server>`, or when nginx, Apache or Caddy holds port 80 or 443, the container listens on `127.0.0.1`, and the installer writes the config of that web server (`proxy_config`).

---

## Tests

- `tests/*.rs`: the HTTP feature tests (`#[laravel::test]`), one file for each resource. They run on SQLite, and on Postgres 17 with `TEST_DATABASE_URL`.
- `tests/setup.rs`, `tests/cli_install.rs` and `tests/cli_*.rs`: the setup page, the install command and the other commands.
- `tests/database.rs`: the migrations and the schema marker of the ingest.
- `tests/docker_files.rs`: the defaults, the start script, the s6 services and the compose files of the image.
- `tests/install_script.rs`: `install.sh` against a fake `docker`, `ss` and `pgrep` (`tests/install_support`). `tests/install_docs.rs` compares the proxy configs of the README with the output of `install.sh`.
- `tests/ingest/`, `tests/alerts/` and `tests/mcp/`: one test binary each, so the build links fewer binaries. `tests/ingest/` has the ingest routes, the worker, the abuse limits, the refused events and the schema wait, through the test app.
- `tests/support/`: the shared setup of the feature tests. Each `workspace` function returns (User, Organization, Project). `crates/ingest-core` has the tests of the normalization, the scrubber and the grouping.
- `resources/js/**/*.test.ts(x)`: the Vitest unit tests of the frontend. `tests/e2e`: the Playwright suite with axe, against the binary. `e2e:seed` also writes the GitHub rows of the Storefront project (`console::e2e_github`): an app whose key does not parse, so no page calls GitHub, and an issue with suspect commits, commit references and tickets.
- `scripts/test-image.sh <image>`: runs the image and checks the ingest limits, the app key rules, the health check during the start and the stop time.
- `scripts/test-proxies.sh <image>`: runs the image behind nginx, Apache and Caddy containers on the host network, with the configs of `install.sh`. It checks TLS, the forwarded client address, an ingest batch and a source map upload of 30 MB.
- `scripts/test-upgrade.sh <image>`: the v0.2.0 image (PHP) writes data to a volume. Then the new image starts on that volume. The script checks the migrations, the key file, the old password and the encrypted channel settings. It also checks that each old project has one Mothtrap server key (shown only as a hint) and one browser key. Then it checks that a rotated server key shows one time. The old DSN gets `404`, and an event of the browser key on the v1 route makes a new issue. With `--from-rust <tag>`, a Rust image of that tag writes the data with `install` and `demo`.

CI runs `cargo fmt`, `cargo clippy -D warnings`, `cargo test` on SQLite and on Postgres 17, the frontend checks, the binary on a new database, the Playwright e2e suite against the binary, and the Docker build with `scripts/test-image.sh`, `scripts/test-proxies.sh` and `scripts/test-upgrade.sh`.

---

## Key Patterns & Conventions

- The app owns the schema. The ingest reads the migration marker and writes nothing until the schema is the expected schema.
- Times are UTC. The ingest writes the text format `YYYY-MM-DD HH:MM:SS`. Write and compare times through `support::utc`, so text comparison and `ORDER BY` work on SQLite.
- The time library is an exception in the ingest. The app uses jiff and `support::utc`. The ingest (`src/ingest/` and `crates/ingest-core`) uses chrono, with `ingest::store::db_time` for the text format. Both write the same `YYYY-MM-DD HH:MM:SS` UTC text, so the two sides compare their times correctly. Keep chrono in the ingest. Do not add chrono to the app code. `cargo audit` shows chrono as unmaintained (RUSTSEC-2026-0543), with no fixed version. `.cargo/audit.toml` ignores only this advisory, so the audit in CI passes.
- Do not write SQL for one database engine. The code must work on SQLite and on Postgres.
- A project of another organization answers 404, not 403. A restricted project of another team also answers 404.
- Do not read the projects of an organization for a user without `project_access::visible_to`. Do not list the members of a project without `project_access::can_open`.
- A handler gets the record of its route only from an extractor of `http::access`. Do not take `Project` or the project id from `Params` in a handler.
  - Web project routes: `ProjectMember` (each member who can open the project, else 404), `ProjectManager` (also 403 for a role below admin) or `ProjectIssue` (also the issue of the route).
  - Organization routes: `Membership` (the current organization), `OrganizationManager` (admin or owner), `ManagedChannel` and `ManagedInvitation` (404 for another organization).
  - REST API: `ApiProject`, `ApiProjectManager`, `ApiIssue` and `ApiOrganizationManager`, for the user of the token.
  - `tests/project_routes.rs` sends each project route of the web and each project and issue route of the API as a user of another organization and as a member of another team, and expects 404.
- The ids of the users, the organizations, the projects and the issues have their own types (`models::ids`: `UserId`, `OrganizationId`, `ProjectId`, `IssueId`). Use them in a function that takes an id, so two ids in the wrong order do not compile. Each type is an `i64` in the database, in JSON and in a route parameter. The ingest keeps plain `i64` ids.
- Each Mothtrap command accepts `--json` and writes one JSON object to stdout. Messages go to stderr.
- Docs, log lines and user-facing text use Simple English (ASD-STE100).
