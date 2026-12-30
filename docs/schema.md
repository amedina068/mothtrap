# The database contract between the dashboard and the ingest

This document lists each table that the ingest (`src/ingest/`) reads or writes. The dashboard code of the same app reads these tables. In the "Writer" column, "Rust" is the ingest and "Laravel" is the dashboard code of the app: its migrations, models and actions. The test `tests/schema_document.rs` compares each table here with the migrated database, on SQLite and on Postgres.

## Rules for the ingest and the dashboard

- The app owns the schema. Each change to a table is a migration in `database/migrations/`. The ingest never runs DDL.
- The ingest worker writes only when the `migrations` table has a row for `EXPECTED_MIGRATION` (`src/ingest/store/schema.rs`). If a migration changes a table in this document, set `EXPECTED_MIGRATION` to its name.
- A migration that only changes indexes does not change `EXPECTED_MIGRATION`. The ingest does not wait for it. With the old indexes, it writes the same rows, and only its queries are slower. Examples are `2026_12_16_000100_index_set_null_foreign_keys` and `2026_12_24_000200_index_the_slow_queries`.
- SQLite: the scheduler runs `PRAGMA optimize=0x10012` each day at 04:00 (`mothtrap:database-optimize`). It updates the statistics of the query planner. Each query must also have a good plan with no statistics, because a new install has none. `tests/query_plans.rs` checks both.
- SQLite has one writer. A job that changes many rows commits small batches and waits between them. `events:prune` and the purge of a deleted project remove at most 1,000 events in one transaction, then wait 100 ms.
- The ingest uses the default database connection of the app (`src/config/database.rs`): `DB_CONNECTION` (`sqlite` or `pgsql`), `DB_DATABASE`, `DB_HOST`, `DB_PORT`, `DB_USERNAME`, `DB_PASSWORD`, and `DB_SEARCH_PATH` (Postgres, default `public`).
- SQLite: the connection uses WAL mode and foreign keys on. `mothtrap migrate` is the one command that runs with the foreign keys off (`app::for_command`), so an upgrade does not check the whole database.
- SQLite: the connection uses `synchronous = FULL`. The ingest removes a batch from the spool after the commit, so the commit must be on the disk then.
- SQLite: the framework starts each transaction with `BEGIN IMMEDIATE`. The transaction takes the write lock at its start and waits for another writer, up to the busy timeout. Thus a transaction that reads and then writes does not get `database is locked` when another connection writes after the read. A transaction that only reads also stops the ingest, so the app starts none on SQLite.
- Postgres 17 is the second database. MySQL is not supported.

## Value formats

| Kind | SQLite | Postgres |
|---|---|---|
| Id | `integer`. Rust reads and writes `i64`. | `bigint` (`integer` in `migrations`) |
| Time | Text in UTC with the format `YYYY-MM-DD HH:MM:SS`, for example `2026-12-11 10:00:00`. No `T`, no fraction, no zone. Laravel writes this format, and Rust must write the same format, so text comparison and `ORDER BY` work. | `timestamp(0) without time zone`, in UTC |
| Boolean | `0` or `1` | `boolean` |
| UUID | Lowercase text with hyphens, 36 characters, for example `0f8fad5b-d9cb-469f-a165-70867728950e` | `uuid` |
| JSON | Text | `json` |
| Binary | `blob` | `bytea` |

SQLite does not check the length of a `varchar`. Postgres does. Rust must cut each string to the length in the Postgres type before it writes. Count the length in characters, not in bytes.

## Who writes what

"Writer" names the process that writes the column. "Laravel, Rust" means that both processes write the column. The notes say when.

Rust writes `events`, `event_tags`, `issue_hourly_counts`, `issue_sampled_counts`, `project_event_losses`, `issue_environments`, `issue_releases`, `issue_clients`, `issue_terms`, `issue_signals`, and `deploys`. Rust inserts `issues`, `releases`, and `environments`, and updates the counters of `issues`. For the first issue of a project, Rust also sets `projects.platform` if it is null. For a deploy, Rust also updates `released_at` and the commit columns of `releases`. Rust also inserts the `regressed` and `level_raised` rows of `issue_activity`, and an `unmuted` row when an event ends a mute. Rust also updates the two counters of `discarded_groups`. Laravel writes everything else, and the state columns of `issues`. Laravel also deletes old rows of `events` (retention), and deletes projects and their rows.

## Tables

### `migrations`

Laravel writes this table when it runs a migration. Rust reads it at start. If the row is missing, Rust reads it again every 2 seconds.

| Column | SQLite | Postgres | Null | Writer | Notes |
|---|---|---|---|---|---|
| `id` | `integer` | `integer` | no | Laravel | |
| `migration` | `varchar` | `character varying(255)` | no | Laravel | Rust looks for the row `migration = EXPECTED_MIGRATION`. |
| `batch` | `integer` | `integer` | no | Laravel | |

### `projects`

Rust reads the projects into a memory cache. The cache reloads when `COUNT(*)` or `MAX(updated_at)` changes. Rust checks every 5 seconds.

| Column | SQLite | Postgres | Null | Writer | Notes |
|---|---|---|---|---|---|
| `id` | `integer` | `bigint` | no | Laravel | Rust reads it. |
| `organization_id` | `integer` | `bigint` | no | Laravel | |
| `team_id` | `integer` | `bigint` | yes | Laravel | Not in use. `project_team` has the teams of a project. |
| `name` | `varchar` | `character varying(255)` | no | Laravel | |
| `slug` | `varchar` | `character varying(255)` | no | Laravel | Unique in an organization. |
| `platform` | `varchar` | `character varying(32)` | yes | Laravel, Rust | Null until a person chooses one. If it is null, Rust sets it from the SDK and the platform of an event that makes a new issue. |
| `grouping_version` | `integer` | `smallint` | no | Laravel | Not in use. v0.9.2 and older read it, so the column stays for a downgrade. Default `1`. |
| `scrub_defaults` | `tinyint(1)` | `boolean` | no | Laravel | Rust reads it. When true, Rust applies the default PII rules. Default true. |
| `scrub_rules` | `text` | `json` | yes | Laravel | Rust reads it. The extra PII rules of the project: a JSON array of lowercase key words, for example `["iban","phone"]`. A value under a key that contains one of the words becomes `[Filtered]`, as with PII rule 3. Rust also reads the items `{"type": "key", "value": "iban"}` (the same rule) and `{"type": "pattern", "value": "ACC-[0-9]+"}` (each match of the regular expression, in the places of PII rule 4). Rust ignores an item that it cannot read. |
| `scrub_allow` | `text` | `json` | yes | Laravel | Rust reads it. The exact names of the keys that PII rule 3 does not filter: a JSON array, for example `["session_kind"]`. The comparison ignores the case, `-` and `_`. A word of `scrub_rules` wins. Null means no name. |
| `hide_emails` | `tinyint(1)` | `boolean` | no | Laravel | Rust reads it. When true, the default PII rules also filter each email address. Default false. |
| `is_restricted` | `tinyint(1)` | `boolean` | no | Laravel | The ingest does not read it. When true, only the teams of `project_team`, the admins and the owners can open the project. Default false. |
| `rate_limit_per_minute` | `integer` | `integer` | yes | Laravel | Rust reads it. The events that the project accepts each minute. Null means that the ingest uses `MOTHTRAP_DEFAULT_RATE_LIMIT`, unless the key has a limit. The column has no default. `actions::create_project` gives each new project `1000`. |
| `issue_limit_per_minute` | `integer` | `integer` | yes | Laravel | Rust reads it. The events of one issue and one key in one clock minute that keep their details (see "The limit of an issue"). Null means no limit. Default `100`. |
| `event_retention_days` | `integer` | `smallint` | no | Laravel | The retention job of Laravel reads it. Default `90`. |
| `deleted_at` | `datetime` | `timestamp(0) without time zone` | yes | Laravel | The ingest does not read it. A project delete sets it and deletes the keys of the project in the same transaction. The `PurgeProject` job then deletes the rows of the project in batches, and the project row last. The dashboard hides a project with a value, and the alert dispatcher sends nothing for its signals. |
| `issues_deleted_at` | `datetime` | `timestamp(0) without time zone` | yes | Laravel | The ingest does not read it. The time of the first delete of an issue in the project. The purge removes the issue, so this column tells a project with no issue left from a new project. It does not change `updated_at`. |
| `created_at` | `datetime` | `timestamp(0) without time zone` | yes | Laravel | |
| `updated_at` | `datetime` | `timestamp(0) without time zone` | yes | Laravel | Rust reads it to reload the cache. |

### `project_keys`

A Mothtrap key (`kind = rustybar`), a Sentry public key (`kind = sentry`) or a Rollbar access token (`kind = rollbar`). Since v0.9.0, the Sentry keys and the Rollbar tokens stay in the table, but they open no route. Rust reads the keys into a memory cache. The cache reloads when `COUNT(*)` or `MAX(updated_at)` changes. Rust checks every 5 seconds. After a reload for a change, the next check reloads one more time, because a change in the same second as the reload does not change `MAX(updated_at)`. When a request has a key that the cache does not have, Rust looks for this key in the table one time, so a new key works at once. One process does at most 20 of these reads each second, and 5 for each client address. To turn off a key, Laravel sets `is_active` to false. A delete of a project deletes its keys, and the count changes.

| Column | SQLite | Postgres | Null | Writer | Notes |
|---|---|---|---|---|---|
| `id` | `integer` | `bigint` | no | Laravel | |
| `project_id` | `integer` | `bigint` | no | Laravel | Rust reads it. |
| `name` | `varchar` | `character varying(100)` | no | Laravel | |
| `kind` | `varchar` | `character varying(20)` | no | Laravel | Rust reads it. `rustybar`, `sentry` or `rollbar`. A Mothtrap key opens the ingest protocol v1. A Sentry key or a Rollbar token is a row of v0.8.0 or older. It opens no route. |
| `public_key` | `varchar` | `character varying(64)` | no | Laravel | Rust reads it. Unique. A Sentry key is 32 lowercase hex characters. A Rollbar token is 32 lowercase hex characters. A Mothtrap browser key is `mtp_` and 32 lowercase hex characters. For a Mothtrap server key (`mts_` and 32 lowercase hex characters), the column holds only its digest: `mts_<last 4 characters>:sha256:<SHA-256 of the full key, base64url>`, 59 characters. A key of v0.4.0 keeps its prefix `rbp_` or `rbs_`, also in its digest. To find a server key, compute the digest of the presented key with `actions::project_keys::digest`. |
| `scope` | `varchar` | `character varying(32)` | yes | Laravel | Rust reads it. For a Rollbar token: `post_server_item` or `post_client_item`. For a Mothtrap key: `server` or `browser`. Null for a Sentry key. |
| `is_active` | `tinyint(1)` | `boolean` | no | Laravel | Rust reads it. Rust refuses a key that is not active, with `403`. |
| `rate_limit_per_minute` | `integer` | `integer` | yes | Laravel | Rust reads it. Null means no key limit. |
| `allowed_origins` | `text` | `json` | yes | Laravel | Rust reads it into the key cache. Only for a Mothtrap browser key: a JSON array of origins, for example `["https://shop.example.com","https://*.example.com"]`. Each entry is lowercase, with no path, no trailing slash and no default port. `*.` matches exactly one DNS label. At most 20 entries. Null allows each origin. With a list, Rust refuses a request with no `Origin` header or with another origin (`403 origin_not_allowed`), and echoes an allowed origin in `Access-Control-Allow-Origin`. Rust reads a value that is not a valid list as a list that allows no origin. |
| `last_used_at` | `datetime` | `timestamp(0) without time zone` | yes | Rust | Rust writes it at most one time each minute for each key. Rust must not change `updated_at` when it writes this column. |
| `created_at` | `datetime` | `timestamp(0) without time zone` | yes | Laravel | |
| `updated_at` | `datetime` | `timestamp(0) without time zone` | yes | Laravel | Rust reads it to reload the cache. |

### `issues`

One row for each group of events. Rust inserts the row for a new fingerprint and updates the counters. Laravel changes the state when a user acts.

On a new event for an existing issue, Rust sets `last_seen`, adds 1 to `times_seen`, sets `last_release` when the event has a release, and sets `updated_at`.

The limit of an issue: when an issue has `projects.issue_limit_per_minute` stored events of one key in one clock minute, Rust only counts the other events of that key and minute. A counted event has no `events` row and no `event_tags` rows. It adds 1 to `times_seen`, `times_sampled`, `issue_hourly_counts` and `issue_sampled_counts`, and it sets `last_seen` and the filter pairs. It does not change `users_seen`, because that count reads the stored events. Rust always stores an event that opens the issue, raises its level or fires a threshold rule.

Regression: when `status = 'resolved'`, Rust decides if a new event is a regression. The rule compares releases by the time that the project first saw them, not by their version text. A version such as `cc-1.0.10` does not sort reliably. Rust inserts the `releases` row of a release in the batch of its first event, so a higher `releases.id` means a release that the project saw later. "First seen after X" means "the `releases.id` is higher than the id of X".

The rule has three cases:

- `resolved_in_release` is null ("Resolve"): each new event is a regression.
- `resolved_in_next_release` is false ("Resolve in release X"): `resolved_in_release` is X, the release that has the fix.
  - An event from X is a regression, because X has the fix.
  - An event from a release first seen after X is a regression.
  - An event from a release first seen before X is not a regression.
  - While X has no `releases` row, no event came from X yet. Each event release is older than X, so it is not a regression.
- `resolved_in_next_release` is true ("Resolve in the next release"): `resolved_in_release` is the latest release of the issue at the resolve. The fix ships in a later release.
  - An event from that release, or from a release first seen before it, is not a regression.
  - An event from a release first seen after it is a regression.
  - If that release has no `releases` row, an event from another release is a regression.

In the last two cases, an event with no release is not a regression.

On a regression, Rust sets `status = 'unresolved'`, `resolved_at = NULL`, `is_regression = true`, and `regressed_at`, in the same transaction as the event. Then it writes one `issue_signals` row with `kind = 'regression'` and one `issue_activity` row with `type = 'regressed'`. Rust changes `status` only here and at the end of a mute (see "The end of a mute"). The UPDATE has the condition `status = 'resolved'`. If a user changes the status after Rust reads the issue, Rust keeps that status, counts the event, and writes no regression signal. A muted issue (`status = 'muted'`) gets its events and counters.

The end of a mute: a mute ends in one of four ways.

- `mute_condition = 'worse'` is the mute of the "Mute" button. At the mute, Laravel reads the busiest hour of the issue in the last 30 days (`issue_hourly_counts`) and its rate now as events of one hour. The rate is the highest one of the last 1, 2, 5 and 10 minutes, with the events that Rust only counted. The last 10 minutes always count, and the shorter times count only with 50 events or more. For an issue of less than 10 minutes, the last 10 minutes are the time since `first_seen`, and at least one minute. The larger number is `mute_usual`. `mute_target` is 10 times that number, and at least 50. Rust ends the mute when the events of the last 60 minutes and after the mute reach `mute_target`.
- `mute_condition = 'events'`: Rust ends the mute when `times_seen - mute_baseline` reaches `mute_target`.
- `muted_until`: the command `issues:unmute` ends the mute at that time. `mute_baseline` and `muted_at` then give the events of the mute.
- With none of these columns, only a user ends the mute.

The counts include the events with no details. When Rust ends a mute, it sets `status = 'unresolved'` and the five mute columns to null, in the transaction of the event. The event always keeps its details. Rust writes one `issue_signals` row with `kind = 'regression'` and one `issue_activity` row with `type = 'unmuted'`. `is_regression` does not change, because no user resolved the issue. At the end of a mute with a time, `issues:unmute` writes the same two rows with the condition `date`.

A deleted issue: Laravel sets `status = 'deleted'` and `deleted_at`, sets `fingerprint` to `deleted:<id>` and sets `secondary_hash` to null, in one transaction. No page and no route shows the issue after that, and no event matches it. The `PurgeIssues` job then deletes its rows in steps of 500 events, and the issue row last.

The level of an issue: the insert sets the level of the first event. When a later event is more severe, Rust sets `level` to the level of that event, in the same transaction. A less severe event does not change it. Each rise writes one signal (see `issue_signals`) and one `issue_activity` row with `type = 'level_raised'`.

On a regression, Rust sets `level` to the level of the event that opened the issue, also when that level is lower. Thus a resolve clears a level that one wrong event raised. While an issue is resolved, an event that does not open it does not change `level`, so the later regression can still be a rise. Between two regressions, an issue has at most 5 rises. Until v0.9.2, `level` stayed the level of the first event. The upgrade does not change the old rows. The next event that is more severe raises the level.

| Column | SQLite | Postgres | Null | Writer | Notes |
|---|---|---|---|---|---|
| `id` | `integer` | `bigint` | no | Rust | |
| `project_id` | `integer` | `bigint` | no | Rust | |
| `fingerprint` | `varchar` | `character varying(64)` | no | Rust | The SHA-256 of the grouping input, as 64 lowercase hex characters. Unique in a project. |
| `secondary_hash` | `varchar` | `character varying(64)` | yes | Rust | The SHA-256 of all the frames. An event that matches the fingerprint or the secondary hash joins the issue. |
| `grouping_version` | `integer` | `smallint` | no | Rust | The version of the grouping rules that made `fingerprint` and `secondary_hash`: `1` until v0.9.2, then `2`. An error of an inline script has `3`. The next event of an issue with an older version gives the issue the new hashes (`ARCHITECTURE.md`, "Grouping"). |
| `title` | `varchar` | `character varying(1024)` | no | Rust | Set at insert. For an exception: `Type: message`. |
| `culprit` | `varchar` | `character varying(1024)` | yes | Rust | Set at insert. The function or the route of the top in-app frame. |
| `level` | `varchar` | `character varying(16)` | no | Rust | The level of the most severe event since the insert or since the last regression (see "The level of an issue"). `fatal`, `critical`, `error`, `warning`, `info`, or `debug`. The severity of `critical` is between `error` and `fatal`. |
| `platform` | `varchar` | `character varying(32)` | yes | Rust | Set at insert. The platform of the event, for example `php` or `javascript`. |
| `status` | `varchar` | `character varying(20)` | no | Laravel, Rust | `unresolved`, `resolved`, `muted`, or `deleted`. Default `unresolved`. Rust writes only a regression and the end of a mute. |
| `is_regression` | `tinyint(1)` | `boolean` | no | Laravel, Rust | Rust sets true on a regression. Laravel sets false when a user resolves the issue. |
| `regressed_at` | `datetime` | `timestamp(0) without time zone` | yes | Rust | The time of the last regression. |
| `resolved_at` | `datetime` | `timestamp(0) without time zone` | yes | Laravel, Rust | Laravel sets it on resolve. Rust sets null on a regression. |
| `resolved_in_release` | `varchar` | `character varying(200)` | yes | Laravel | Rust reads it for the regression rule. "Resolve in release X" sets it to X. "Resolve in the next release" sets it to the latest release of the issue. |
| `resolved_in_next_release` | `tinyint(1)` | `boolean` | no | Laravel | Default `false`. True when the user chose "Resolve in the next release". Rust reads it for the regression rule. The migration `2026_12_15_000100` set it to true on the issues that were resolved in a release before it ran, because the old rule was the "next release" rule. |
| `muted_until` | `datetime` | `timestamp(0) without time zone` | yes | Laravel | The end of a mute with a time. |
| `mute_condition` | `varchar` | `character varying(20)` | yes | Laravel, Rust | `worse` or `events` (see "The end of a mute"). Rust sets the five mute columns to null when an event ends the mute. |
| `mute_target` | `integer` | `bigint` | yes | Laravel, Rust | The count that ends the mute: the events in 60 minutes for `worse`, or the events after the mute for `events`. |
| `mute_usual` | `integer` | `bigint` | yes | Laravel, Rust | The events of the busiest hour before the mute, for `worse`. |
| `mute_baseline` | `integer` | `bigint` | yes | Laravel, Rust | `times_seen` at the mute. Null for a mute with no end, and for a mute from v0.11 or before. |
| `muted_at` | `datetime` | `timestamp(0) without time zone` | yes | Laravel, Rust | The time of the mute. Null when `mute_baseline` is null. |
| `deleted_at` | `datetime` | `timestamp(0) without time zone` | yes | Laravel | The time of the delete. The partial index `issues_deleted_index` on (`project_id`, `deleted_at`) has only the deleted issues. |
| `assigned_user_id` | `integer` | `bigint` | yes | Laravel | The foreign key to `users` sets null on a delete of the user. The index `issues_assigned_user_id_index` serves that delete. |
| `first_seen` | `datetime` | `timestamp(0) without time zone` | no | Rust | Set at insert. |
| `last_seen` | `datetime` | `timestamp(0) without time zone` | no | Rust | |
| `times_seen` | `integer` | `bigint` | no | Rust | The count of events. Default `0`. |
| `times_sampled` | `integer` | `bigint` | no | Rust | The events of `times_seen` that Rust counted and did not store. Default `0`. |
| `users_seen` | `integer` | `integer` | no | Rust | The count of distinct users. Default `0`. Rust adds 1 when the event has a `user_id` and no other event of the issue has that `user_id`. An event with no `user_id` does not count. When the retention job deletes the events, a user can count again. |
| `first_release` | `varchar` | `character varying(200)` | yes | Rust | Set at insert. |
| `last_release` | `varchar` | `character varying(200)` | yes | Rust | |
| `created_at` | `datetime` | `timestamp(0) without time zone` | yes | Rust | Set at insert. |
| `updated_at` | `datetime` | `timestamp(0) without time zone` | yes | Laravel, Rust | Each process sets it when it changes the row. |

### `events`

One row for each accepted event. Only Rust inserts. The retention job of Laravel deletes old rows in batches of 1,000.

The order of the events of an issue is `received_at`, then `id`. The spool can give the database an event after newer events, so the order of the ids is not the order of the receive times. The issue page, the REST API and the MCP tools use this order.

| Index | Columns | Use |
|---|---|---|
| `events_project_id_event_id_unique` | `project_id`, `event_id` | The duplicate check of the ingest, and each read of one event by its id. |
| `events_issue_id_received_at_index` | `issue_id`, `received_at` | Postgres only. The events of an issue in their order, and the threshold rules. |
| `events_issue_id_received_at_client_index` | `issue_id`, `received_at`, `id`, `browser`, `os`, `device` | SQLite only. The same use, and the browsers, the systems and the devices of the tag summary. SQLite keeps these columns after the payload in the row, so the summary reads only the index. |
| `events_project_id_received_at_index` | `project_id`, `received_at` | The retention job, the first event and the recent event counts. |
| `events_project_id_user_id_issue_id_index` | `project_id`, `user_id`, `issue_id` | The ingest asks if an issue saw a user before. |
| `events_project_id_release_received_at_index` | `project_id`, `release`, `received_at` | The numbers of the releases page. The query reads only the index. |

| Column | SQLite | Postgres | Null | Writer | Notes |
|---|---|---|---|---|---|
| `id` | `integer` | `bigint` | no | Rust | |
| `project_id` | `integer` | `bigint` | no | Rust | |
| `issue_id` | `integer` | `bigint` | no | Rust | |
| `event_id` | `varchar` | `uuid` | no | Rust | Unique in a project. A repeated id is a duplicate, and Rust drops the event. For a browser event of a crawler, Rust makes it from the id of the SDK and the data, because a crawler gives the same id to different errors. |
| `received_at` | `datetime` | `timestamp(0) without time zone` | no | Rust | The time when the server accepted the event. |
| `occurred_at` | `datetime` | `timestamp(0) without time zone` | yes | Rust | The time that the SDK sent in the event. |
| `environment` | `varchar` | `character varying(64)` | yes | Rust | |
| `release` | `varchar` | `character varying(200)` | yes | Rust | |
| `level` | `varchar` | `character varying(16)` | no | Rust | The same values as `issues.level`. |
| `platform` | `varchar` | `character varying(32)` | yes | Rust | |
| `user_id` | `varchar` | `character varying(128)` | yes | Rust | The id of the user in the app that sent the event (`user.id` of the event). It is not a Mothtrap user. |
| `payload` | `blob` | `bytea` | no | Rust | The normalized event after the PII scrubber, as JSON compressed with gzip. `docs/event-model.md` describes the JSON. Laravel reads the column with `support::event_payload`. |
| `payload_size` | `integer` | `integer` | no | Rust | The size of the JSON before compression, in bytes. |
| `browser` | `varchar` | `character varying(64)` | yes | Rust | The name of the browser from the user agent, with no version, for example `Chrome`. |
| `os` | `varchar` | `character varying(64)` | yes | Rust | The system from the user agent, for example `iOS`. |
| `device` | `varchar` | `character varying(64)` | yes | Rust | The device from the user agent, for example `iPhone`. |

`browser`, `os` and `device` are null in these cases: the user agent does not tell the value, the app sent a tag with the same key, or the event is from before the migration `2026_12_25_000100_add_event_clients`. The tag summary of the issue page adds the counts of these columns to the counts of the tags. The columns come after `payload`, so SQLite reads each page of a large payload to find them in the row. The index `events_issue_id_received_at_client_index` has the columns too, so the summary does not read the row.

### `event_tags`

One row for each tag of an event. `project_id` and `issue_id` are copies of the event columns, so a tag search needs no join. The foreign key on `event_id` deletes the tags with the event.

| Column | SQLite | Postgres | Null | Writer | Notes |
|---|---|---|---|---|---|
| `id` | `integer` | `bigint` | no | Rust | |
| `event_id` | `integer` | `bigint` | no | Rust | `events.id`, not the UUID. |
| `project_id` | `integer` | `bigint` | no | Rust | |
| `issue_id` | `integer` | `bigint` | no | Rust | |
| `key` | `varchar` | `character varying(64)` | no | Rust | |
| `value` | `varchar` | `character varying(200)` | no | Rust | |

An event has at most 200 rows (`ingest_core::limits::MAX_TAGS`). An event from before this limit can have more.

The tag summary of the issue page counts in the database. It starts at the newest event of the issue, and stops after 5,000 events or 50,000 tags. It reads at most 200 tags of each event. It gives at most 100 keys with 5 values each, and `omitted_tags` has the number of the other keys. The keys `environment`, `release`, `browser`, `os` and `device` come first, then the keys of the most events. If an issue has more than 10 tags for each event, the summary can count fewer than 5,000 events. The page then says "Newest events, at most 5,000". The counts of `environment`, `release`, `browser`, `os` and `device` from the columns of `events` always have the 5,000 events.

The tag filter of the issue list (`tag=key:value`) reads this table on Postgres. On SQLite, it reads `issue_terms`, and it reads this table until the job `IndexOldEvents` ends. The filter trims the key and the value. The ingest stores a tag value as sent. It cuts the value to 200 characters, but it does not trim it. So a value with a space at the start or at the end cannot be a filter. For the keys `browser`, `os` and `device`, the filter also reads `issue_clients`.

The indexes are `(issue_id, key, value)` and `(event_id)`. Postgres also has `(project_id, key, value)`, and it starts there for a rare tag. SQLite does not have this index: SQLite used it for each issue of the list, and read each tag row with that value. SQLite needed tens of seconds to test the tags of a large project with this table, so it reads `issue_terms`.

Known limit: for a common tag, Postgres walks the issues of the current status in list order and probes `(issue_id, key, value)` for each issue. Postgres estimates the frequency of a tag over all statuses. So a tag that only issues of another status have looks common, and Postgres walks every issue of the current status. At 800,000 unresolved issues, this took 540 ms. If this limit becomes a problem, create a covering index `(project_id, key, value, issue_id)` with `CREATE INDEX CONCURRENTLY`. Then drop the index `(project_id, key, value)`, because the new index starts with the same columns.

### `issue_hourly_counts`

One row for each issue and each hour. The primary key is `(issue_id, hour)`. The rows stay when the retention job deletes the events. Rust adds to a row with this SQL, on SQLite and on Postgres:

```sql
INSERT INTO issue_hourly_counts (issue_id, project_id, hour, count) VALUES (?, ?, ?, ?)
ON CONFLICT (issue_id, hour) DO UPDATE SET count = issue_hourly_counts.count + excluded.count
```

| Column | SQLite | Postgres | Null | Writer | Notes |
|---|---|---|---|---|---|
| `issue_id` | `integer` | `bigint` | no | Rust | |
| `project_id` | `integer` | `bigint` | no | Rust | |
| `hour` | `datetime` | `timestamp(0) without time zone` | no | Rust | The start of the hour in UTC, for example `2026-12-11 10:00:00`. |
| `count` | `integer` | `integer` | no | Rust | Default `0`. |

### `issue_sampled_counts`

The events that Rust counted and did not store, for each issue, 10 seconds, level and environment. The primary key is `(issue_id, bucket, level, environment)`. A threshold rule adds these counts to the stored events, so a rule fires at the same count with and without a limit. A row counts only when its full 10 seconds are in the window of the rule. An issue that loops for a full day adds at most 8,640 rows for each level and environment. The prune job removes the rows after 8 days, because the longest window is 7 days. The index on `bucket` serves that delete.

| Column | SQLite | Postgres | Null | Writer | Notes |
|---|---|---|---|---|---|
| `issue_id` | `integer` | `bigint` | no | Rust | Foreign key to `issues`, cascade on delete. |
| `bucket` | `datetime` | `timestamp(0) without time zone` | no | Rust | The start of the 10 seconds in UTC, for example `2026-12-11 10:00:20`. |
| `level` | `varchar` | `character varying(16)` | no | Rust | The level of the events. |
| `environment` | `varchar` | `character varying(64)` | no | Rust | The environment of the events. An empty text means that the events have no environment. |
| `count` | `integer` | `bigint` | no | Rust | |

### `project_event_losses`

The events that the ingest refused or dropped, for each project, hour and reason. The primary key is `(project_id, hour, reason)`. Rust counts in memory and adds the counts to the rows every 2 seconds and at shutdown. Thus a storm writes at most 7 rows for each project and hour. The issue list, `GET /api/v1/projects/{project}/health` and the MCP tool `get-project` show the counts of the last 24 hours. The prune job removes the rows after 30 days. The index on `hour` serves that delete.

If Rust refuses a request before it reads the body, the request counts as 1 event. An SDK can send a refused event again, so an event can be in this table and in `events`.

| Column | SQLite | Postgres | Null | Writer | Notes |
|---|---|---|---|---|---|
| `project_id` | `integer` | `bigint` | no | Rust | Foreign key to `projects`, cascade on delete. |
| `hour` | `datetime` | `timestamp(0) without time zone` | no | Rust | The start of the hour in UTC. |
| `reason` | `varchar` | `character varying(32)` | no | Rust | `key_limit`, `project_limit`, `address_limit`, `server_busy` (the spool is full or no decode slot is free), `too_large`, `invalid` or `not_stored` (the disk or the database refused the event). |
| `count` | `integer` | `bigint` | no | Rust | |
| `last_at` | `datetime` | `timestamp(0) without time zone` | no | Rust | The time of the newest event of the row. |

### `discarded_groups`

The errors that a user deleted with "Delete and discard". Laravel inserts the row in the transaction of the delete. When an event matches no issue, Rust looks for its group here, by the fingerprint and then by the secondary hash. When a group matches, Rust adds the event to `events` and stores nothing else. A delete of the row stops the discard. The row keeps the title and the culprit until then. An event of an existing issue does not read this table, unless it is an event of an inline script (`ARCHITECTURE.md`, "Grouping").

| Column | SQLite | Postgres | Null | Writer | Notes |
|---|---|---|---|---|---|
| `id` | `integer` | `bigint` | no | Laravel | |
| `project_id` | `integer` | `bigint` | no | Laravel | Foreign key to `projects`, cascade on delete. Unique with `fingerprint`. |
| `fingerprint` | `varchar` | `character varying(64)` | no | Laravel, Rust | The fingerprint of the deleted issue. |
| `secondary_hash` | `varchar` | `character varying(64)` | yes | Laravel, Rust | The secondary hash of the deleted issue. Index with `project_id`. |
| `grouping_version` | `integer` | `smallint` | no | Laravel, Rust | The version of the rules that made the two hashes. The next event of a group with version 1 gives it the hashes of version 2. A group with version 2 keeps its hashes, also when the event is of an inline script. |
| `title` | `varchar` | `character varying(1024)` | no | Laravel | A copy of the column of the deleted issue. |
| `culprit` | `varchar` | `character varying(1024)` | yes | Laravel | A copy of the column of the deleted issue. |
| `level` | `varchar` | `character varying(16)` | no | Laravel | A copy of the column of the deleted issue. |
| `platform` | `varchar` | `character varying(32)` | yes | Laravel | A copy of the column of the deleted issue. An event of a browser key gives the new hashes only to a group with `javascript`. |
| `discarded_by_user_id` | `integer` | `bigint` | yes | Laravel | The foreign key to `users` sets null on a delete of the user. |
| `events` | `integer` | `bigint` | no | Rust | The events that Rust counted and did not store. Default `0`. |
| `last_event_at` | `datetime` | `timestamp(0) without time zone` | yes | Rust | The time of the newest one. |
| `created_at` | `datetime` | `timestamp(0) without time zone` | no | Laravel | The time of the delete. |

### `issue_environments`

One row for each distinct (issue, environment) pair. The issue filter reads this table, not `events`, so the filter cost grows with the issue count and not with the event count. Rust writes a pair for a new issue and for an existing issue, in the transaction of the event, with this SQL on SQLite and on Postgres:

```sql
INSERT INTO issue_environments (project_id, issue_id, environment) VALUES (?, ?, ?)
ON CONFLICT (issue_id, environment) DO NOTHING
```

- Rust runs the statement one time for each distinct pair in a batch, not one time for each event. An event with no environment writes no pair.
- The value is the value of `events.environment`, with the same cut to 64 characters.
- An issue has at most 100 environments, because anyone with the public browser key can invent a name. Over the limit, the names that the issue has stay, and the filter does not find the new one.
- The primary key is `(issue_id, environment)`. It also serves the cascade delete of an issue. The index `(project_id, environment, issue_id)` serves the filter.
- `issue_id` has a foreign key to `issues` with `ON DELETE CASCADE`. `project_id` has no foreign key, as in `event_tags`.
- The rows stay when the retention job deletes the events, as in `issue_hourly_counts`. The filter shows each environment that the issue ever had, not only the environments of the kept events.
- The migration `2026_12_12_000200_backfill_issue_filter_pairs` writes the pairs of the events from before the pair tables, one time, in chunks of 200 issues. The ingest waits until it is done, because `EXPECTED_MIGRATION` is a later migration.

| Column | SQLite | Postgres | Null | Writer | Notes |
|---|---|---|---|---|---|
| `project_id` | `integer` | `bigint` | no | Rust | A copy of `issues.project_id`. |
| `issue_id` | `integer` | `bigint` | no | Rust | |
| `environment` | `varchar` | `character varying(64)` | no | Rust | |

### `issue_releases`

One row for each distinct (issue, release) pair. Rust writes it with the rules of `issue_environments`, in the same transaction:

```sql
INSERT INTO issue_releases (project_id, issue_id, "release") VALUES (?, ?, ?)
ON CONFLICT (issue_id, "release") DO NOTHING
```

- The value is the value of `events.release`, with the same cut to 200 characters. An event with no release writes no pair.
- An issue has at most 1,000 releases. At the limit, a new release takes the place of the oldest release that can go. The age of a release is its `releases.id`.
  - A release with a deploy or a source map stays.
  - The 500 oldest releases of the issue stay.
  - The new release leaves only when no other release can go. The ingest then does not add it, unless it has a deploy or a source map.
- The primary key is `(issue_id, release)`. The index `(project_id, release, issue_id)` serves the filter.
- The rows stay when the retention job deletes the events.
- The backfill migration also writes a pair for `issues.first_release` and `issues.last_release`, because the retention job can delete the events of these releases.

| Column | SQLite | Postgres | Null | Writer | Notes |
|---|---|---|---|---|---|
| `project_id` | `integer` | `bigint` | no | Rust | A copy of `issues.project_id`. |
| `issue_id` | `integer` | `bigint` | no | Rust | |
| `release` | `varchar` | `character varying(200)` | no | Rust | |

### `issue_clients`

One row for each distinct browser, system and device of an issue. The tag filter of the issue list reads it for the keys `browser`, `os` and `device`. Rust writes it in the transaction of the events.

- Rust reads the rows of a batch with one query for each 100 values. It writes a row only when the value is new or when `last_seen_day` is older than the day of the event. The worker remembers up to 100,000 values of the day, so most batches send no query.
- An issue has at most 100 values for each key. Anyone with the public browser key can invent a device. Over the limit, the event keeps its columns, and the tag summary counts them, but the filter does not find the value.
- The primary key is `(issue_id, key, value)`. It also serves the cascade delete of an issue. The index `(project_id, key, value, issue_id)` serves the filter and the retention job.
- The retention job deletes a row when `last_seen_day` is before the day of the oldest event that the project keeps. It deletes in batches of 1,000 rows. `issue_environments` and `issue_releases` keep their rows.
- The migration writes no row for the old events.

| Column | SQLite | Postgres | Null | Writer | Notes |
|---|---|---|---|---|---|
| `project_id` | `integer` | `bigint` | no | Rust | A copy of `issues.project_id`. |
| `issue_id` | `integer` | `bigint` | no | Rust | Foreign key to `issues`, cascade on delete. |
| `key` | `varchar` | `character varying(16)` | no | Rust | `browser`, `os` or `device`: the name of the column of `events`. |
| `value` | `varchar` | `character varying(64)` | no | Rust | The value of the column. |
| `last_seen_day` | `datetime` | `timestamp(0) without time zone` | no | Rust | The start of the day of the newest event with the value, in UTC. |

### `issue_terms`

One row for each distinct value of an issue that the issue search finds. Rust writes it in the transaction of the events, for each event that has a row.

| `kind` | `value` |
|---|---|
| `user` | The id, the username or the email of the user of the app. One row for each one that the event has. The username and the email are in lower case. A value that the PII rules filtered gets no row. The values come from the event after the PII rules, so **Hide email addresses** keeps the email of the user (docs/event-model.md, "Email addresses"). |
| `path` | The path of `request.url`, with no domain and no query, in lower case. A segment that is a number, a UUID or a hex text of 16 characters or more is `{id}`. |
| `t:` and the key | The value of a tag. Only SQLite has these rows. The tag filter of Postgres reads `event_tags`. |

- The key of a user is its id, else its username, else its email. `issues.users_seen` gets one more when the issue gets a new key.
- An issue has at most 100 paths. The users and the tags have no limit.
- Rust reads the rows of a batch with one query for each 100 values. It writes a row only when the value is new or when `last_seen_day` is older than the day of the event. The worker remembers the values of the day, so most batches send no query.
- The primary key is `(issue_id, kind, value)`. On SQLite, the table has no rowid, so the primary key is its storage. The index `(project_id, kind, value, issue_id)` serves the search and the retention job. On SQLite, it also has `last_seen_day` as its last column, so the retention job finds the old rows and does not read the table. On Postgres, `value` has the collation `C`, so a search for the start of a path reads one range of the index.
- The retention job deletes a row when `last_seen_day` is before the day of the oldest event that the project keeps.
- The job `IndexOldEvents` writes the rows of the events from before the table.

| Column | SQLite | Postgres | Null | Writer | Notes |
|---|---|---|---|---|---|
| `project_id` | `integer` | `bigint` | no | Rust | A copy of `issues.project_id`. |
| `issue_id` | `integer` | `bigint` | no | Rust | Foreign key to `issues`, cascade on delete. |
| `kind` | `varchar` | `character varying(70)` | no | Rust | |
| `value` | `varchar` | `character varying(200)` | no | Rust | |
| `last_seen_day` | `datetime` | `timestamp(0) without time zone` | no | Rust | The start of the day of the newest event with the value, in UTC. |

### `issue_activity`

The Activity feed of an issue. Laravel inserts a row when a user changes the issue, and when the time of a mute ends. Rust inserts one row on each regression, each rise of the level and each mute that an event ends, in the same transaction as the event.

| Column | SQLite | Postgres | Null | Writer | Notes |
|---|---|---|---|---|---|
| `id` | `integer` | `bigint` | no | Laravel, Rust | |
| `issue_id` | `integer` | `bigint` | no | Laravel, Rust | |
| `user_id` | `integer` | `bigint` | yes | Laravel | The user who acted. Null for a row of Rust and for the end of a mute. The foreign key to `users` sets null on a delete of the user. The index `issue_activity_user_id_index` serves that delete. |
| `type` | `varchar` | `character varying(32)` | no | Laravel, Rust | Rust writes `regressed`, `level_raised` and `unmuted`. Laravel writes `resolved`, `resolved_in_release`, `unresolved`, `muted`, `unmuted`, `assigned`, `unassigned`, `commented`, `ticket_created`, `ticket_linked`, `ticket_unlinked`, `resolved_by_commit` and `commit_referenced`. A `resolved_by_commit` row has no user and holds the commit in `data`. |
| `data` | `text` | `json` | yes | Laravel, Rust | For `regressed`: `{"event_id": "…", "release": "cc-1.0.2"}`. The release is null when the event has no release. For `muted`: `{"until": "2026-12-31T00:00:00Z"}` or `{"condition": "worse", "count": 400}`, and null for a mute with no end. For `unmuted`: `{"condition": "worse", "count": 480, "usual": 40, "muted_at": "2026-12-24T10:00:00Z", "event_id": "…"}`. `usual` is only for `worse`. The condition is `date` for a mute with a time, and `count` is then absent for a mute from v0.11 or before. An old row has null. For `resolved_in_release`: `{"release": "cc-1.0.0"}`, with `"next_release": true` for "Resolve in the next release". For the three ticket types: `{"provider": "github", "external_key": "acme/shop#57", "url": "https://github.com/acme/shop/issues/57"}`. |
| `created_at` | `datetime` | `timestamp(0) without time zone` | no | Laravel, Rust | Default: the current time. |

### `issue_signals`

The outbox from Rust to the Laravel alert dispatcher. Rust inserts a row. Laravel reads the rows with `processed_at IS NULL` in `id` order, sends the notifications, and sets `processed_at`.

Rust writes a signal in these cases:

- `new_issue`: Rust inserted a new issue.
- `regression`: see the regression rule of `issues`. The end of a mute also writes this signal, with `mute` in `data`: the same keys as in the `unmuted` activity row, with no `event_id`. For a mute with a time, Laravel writes the signal, with the newest event of the issue.
- `threshold`: an active `alert_rules` row with `trigger = 'threshold'` matches. Rust writes at most one threshold signal for each rule and each issue in each window. A rule with an `environment` or a `min_level` counts only the events that match both. Rust does not use the level of the issue here, because one event can raise it for a long time. Laravel applies `cooldown_minutes`.
- `escalation`: an event raised the level of an issue. If the same event is a regression, Rust writes only the `regression` signal, with `previous_level` in `data`.

Laravel decides if a signal sends a notification, for example not for a muted issue.

| Column | SQLite | Postgres | Null | Writer | Notes |
|---|---|---|---|---|---|
| `id` | `integer` | `bigint` | no | Rust | |
| `project_id` | `integer` | `bigint` | no | Rust | |
| `issue_id` | `integer` | `bigint` | no | Rust | |
| `kind` | `varchar` | `character varying(32)` | no | Rust | `new_issue`, `regression`, `threshold`, or `escalation`. |
| `event_id` | `varchar` | `uuid` | yes | Rust | The event that made the signal. For a `threshold` signal, it is the last event of the batch that the rule counts. |
| `alert_rule_id` | `integer` | `bigint` | yes | Rust | Set only for `threshold`. The foreign key to `alert_rules` sets null on a delete of the rule. The index `issue_signals_alert_rule_id_index` serves that delete. |
| `data` | `text` | `json` | yes | Rust | For `threshold`: `{"count": 120, "window_minutes": 60, "level": "fatal"}`. Rust stops the count at `threshold_count`, so `count` is the threshold that the issue reached. `level` is the level of the event in `event_id`. For the other kinds: `{"level": "fatal"}`, the level of the issue after the event. If the event raised the level, `data` also has `previous_level`. For each kind, `data` has `"browser_key": true` when the event came from a browser key. Laravel uses it for the windows of `alert_rule_windows` and does not send it to a channel. |
| `created_at` | `datetime` | `timestamp(0) without time zone` | no | Rust | |
| `processed_at` | `datetime` | `timestamp(0) without time zone` | yes | Laravel | |
| `attempts` | `integer` | `smallint` | no | Laravel | The send attempts of the dispatcher. Default `0`. |

### `releases`

Rust inserts a row for each new release that an event or a deploy names, with `ON CONFLICT (project_id, version) DO NOTHING`. A source map upload of the app inserts the same row, and ignores a conflict too. The order of `id` in a project is the order in which the project first saw the releases. The regression rule of `issues` uses this order.

| Column | SQLite | Postgres | Null | Writer | Notes |
|---|---|---|---|---|---|
| `id` | `integer` | `bigint` | no | Laravel, Rust | |
| `project_id` | `integer` | `bigint` | no | Laravel, Rust | |
| `version` | `varchar` | `character varying(200)` | no | Laravel, Rust | Unique in a project. |
| `released_at` | `datetime` | `timestamp(0) without time zone` | yes | Rust | The time of the first deploy of the release: `COALESCE(released_at, deployed_at)` when Rust writes a new deploy. The API and the MCP tools do not send it. |
| `commit_sha` | `varchar` | `character varying(40)` | yes | Laravel, Rust | The commit of the release: 7 to 40 lowercase hex characters. Rust writes it from a new deploy with a commit, with `commit_source = 'deploy'`. The newer deploy wins. The GitHub job `ExpandReleaseCommit` writes it only when it is null. The code links read it before the release name. |
| `commit_source` | `varchar` | `character varying(16)` | yes | Laravel, Rust | Where `commit_sha` came from: `deploy`, or `release_name` for a short SHA of the name that a GitHub job expanded. |
| `commit_repository` | `varchar` | `character varying(200)` | yes | Laravel, Rust | The `owner/name` of the repository that the deploy named, or null. |
| `created_at` | `datetime` | `timestamp(0) without time zone` | yes | Laravel, Rust | |
| `updated_at` | `datetime` | `timestamp(0) without time zone` | yes | Laravel, Rust | |

### `deploys`

Rust inserts a row for each new `deploy` item of protocol 1.2 (`docs/ingest-v1.md`, section 12), with `ON CONFLICT (project_id, client_id) DO NOTHING`. One transaction writes the deploy, its release and its environment when they are new, and the commit of the release. The REST route `POST /api/v1/projects/{project}/releases/{version}/deploys` writes the same rows with the same function (`store::write_deploy`), with no spool. A project delete removes the rows through the foreign keys.

| Column | SQLite | Postgres | Null | Writer | Notes |
|---|---|---|---|---|---|
| `id` | `integer` | `bigint` | no | Rust | |
| `project_id` | `integer` | `bigint` | no | Rust | Foreign key to `projects`, cascade on delete. |
| `release_id` | `integer` | `bigint` | no | Rust | Foreign key to `releases`, cascade on delete. |
| `client_id` | `varchar` | `uuid` | no | Rust | The `id` of the item. Unique with `project_id`, so a retry of the SDK writes no second row. |
| `environment` | `varchar` | `character varying(64)` | no | Rust | Rust also inserts the `environments` row. |
| `commit_sha` | `varchar` | `character varying(40)` | yes | Rust | 7 to 40 lowercase hex characters. |
| `commit_repository` | `varchar` | `character varying(200)` | yes | Rust | `owner/name`, as the SDK sent it. |
| `name` | `varchar` | `character varying(200)` | yes | Rust | A label for people. |
| `url` | `text` | `text` | yes | Rust | An `http://` or `https://` URL of the deploy tool. |
| `started_at` | `datetime` | `timestamp(0) without time zone` | yes | Rust | |
| `finished_at` | `datetime` | `timestamp(0) without time zone` | yes | Rust | |
| `deployed_at` | `datetime` | `timestamp(0) without time zone` | no | Rust | `finished_at`, else `started_at`, else the time when the server received the batch. The index `(project_id, environment, deployed_at)` serves the lookup of the previous deploy of an environment. |
| `created_at` | `datetime` | `timestamp(0) without time zone` | yes | Rust | |

### `source_maps`

Laravel inserts a row for each map of a source map upload (`POST /api/v1/projects/{project}/source-maps`). An upload with no release makes rows with a null `release_id`. The partial unique index `(project_id, debug_id) WHERE release_id IS NULL` keeps one such row for each debug id, and a second upload replaces its content. The content is a file in `MOTHTRAP_SOURCE_MAP_DIR`, at `<project_id>/<sha256>.map`. Rust reads the rows of a release, or the row of a debug id, to apply the maps to the JavaScript frames. Rust writes only `last_used_at`. A project delete removes the rows through the foreign keys.

| Column | SQLite | Postgres | Null | Writer | Notes |
|---|---|---|---|---|---|
| `id` | `integer` | `bigint` | no | Laravel | |
| `project_id` | `integer` | `bigint` | no | Laravel | Foreign key to `projects`, cascade on delete. The index `(project_id, debug_id)` serves the lookup by debug id. |
| `release_id` | `integer` | `bigint` | yes | Laravel | Foreign key to `releases`, cascade on delete. Null for a map with no release. |
| `name` | `varchar` | `character varying(1024)` | no | Laravel | The name of the map, for example `~/build/assets/app-3f9c2a1b.js.map`. Unique with `release_id`. |
| `source_file` | `varchar` | `character varying(1024)` | no | Laravel | The minified file that the map serves, for example `~/build/assets/app-3f9c2a1b.js`. Rust compares it with the URL of a frame. The index `(release_id, source_file)` serves the lookup. |
| `debug_id` | `varchar` | `character varying(36)` | yes | Laravel | A lowercase UUID with hyphens. A row with no release always has it. When more rows of a project have the same id, Rust uses the row with the newest `updated_at`. |
| `sha256` | `varchar` | `character varying(64)` | no | Laravel | The SHA-256 of the content, as hex: the name of the file on disk. |
| `size` | `integer` | `bigint` | no | Laravel | The size of the content in bytes. |
| `last_used_at` | `datetime` | `timestamp(0) without time zone` | yes | Rust | The last time that the worker applied the map to an event. Rust writes it at most one time each hour for each map. `source-maps:prune` and the upload to a full project read it. |
| `created_at` | `datetime` | `timestamp(0) without time zone` | yes | Laravel | |
| `updated_at` | `datetime` | `timestamp(0) without time zone` | yes | Laravel | The last build that has the map: its upload, or its call of `POST .../source-maps/missing` (at most one write each hour). An upload to a full project keeps each map of the last 24 hours. Rust must not change it. |

### `environments`

Rust inserts a row for each new environment that an event names, with `ON CONFLICT (project_id, name) DO NOTHING`. Laravel can hide an environment.

| Column | SQLite | Postgres | Null | Writer | Notes |
|---|---|---|---|---|---|
| `id` | `integer` | `bigint` | no | Rust | |
| `project_id` | `integer` | `bigint` | no | Rust | |
| `name` | `varchar` | `character varying(64)` | no | Rust | Unique in a project. |
| `is_hidden` | `tinyint(1)` | `boolean` | no | Laravel | Default false. |
| `created_at` | `datetime` | `timestamp(0) without time zone` | yes | Rust | |
| `updated_at` | `datetime` | `timestamp(0) without time zone` | yes | Laravel, Rust | |

### `alert_rules`

Rust reads the active threshold rules into a memory cache. The cache reloads when `COUNT(*)` or `MAX(updated_at)` changes. Rust checks every 5 seconds. The rules with `trigger` `new_issue` and `regression` need no Rust code: Laravel matches them to the signals.

| Column | SQLite | Postgres | Null | Writer | Notes |
|---|---|---|---|---|---|
| `id` | `integer` | `bigint` | no | Laravel | Rust reads it. |
| `project_id` | `integer` | `bigint` | no | Laravel | Rust reads it. |
| `name` | `varchar` | `character varying(255)` | no | Laravel | |
| `trigger` | `varchar` | `character varying(32)` | no | Laravel | Rust reads it. `new_issue`, `regression`, or `threshold`. |
| `threshold_count` | `integer` | `integer` | yes | Laravel | Rust reads it. Set for `threshold`. |
| `threshold_window_minutes` | `integer` | `integer` | yes | Laravel | Rust reads it. Set for `threshold`. |
| `environment` | `varchar` | `character varying(64)` | yes | Laravel | Rust reads it. When set, only the events of this environment count. |
| `min_level` | `varchar` | `character varying(16)` | yes | Laravel | When set, a threshold rule counts only the events of this level or of a more severe level (Rust reads it). A rule with another trigger matches only the issues of this level or of a more severe level. A `new_issue` rule also matches one time when an issue rises to this level. |
| `cooldown_minutes` | `integer` | `integer` | no | Laravel | Default `60`. Only a threshold rule uses it, for each issue (see `alert_rule_issues`). `0` turns off the cooldown. The window of `alert_rule_windows` applies to each rule. |
| `is_active` | `tinyint(1)` | `boolean` | no | Laravel | Rust reads it. Default true. |
| `last_fired_at` | `datetime` | `timestamp(0) without time zone` | yes | Laravel | The dispatcher sets it when it sends a notification. The dashboard shows it. The cooldown does not use it. |
| `created_at` | `datetime` | `timestamp(0) without time zone` | yes | Laravel | |
| `updated_at` | `datetime` | `timestamp(0) without time zone` | yes | Laravel | Rust reads it to reload the cache. |

## Tables that only Laravel uses

Rust does not read or write these tables: `users`, `organizations`, `organization_user`, `teams`, `team_user`, `project_team` (the teams that can open a restricted project, unique for each project and team), `notification_channels`, `alert_rule_channel`, `alert_incidents` (the open PagerDuty incidents, one row for each channel and issue, with the key that closes the incident), `alert_incident_closes` (the closes that wait until PagerDuty takes them, one row for each incident), `alert_rule_issues` (the time of the last threshold alert of each rule for each issue, for the cooldown), `alert_rule_windows` (the current windows of each rule, one for the server keys and one for the browser keys: the start, the sent alerts, the held alerts and at most 5 held issues), `issue_comments`, `organization_invitations`, `user_identities` (the identity of a user at the identity provider of single sign-on: the issuer and the subject, unique together, and one for each user and issuer), `personal_access_tokens` (the API tokens), `device_authorizations` (the device logins of the client CLI, with the SHA-256 of each device code, deleted after they expire), `project_repositories` (the repository link of the code links, one row for each project at most), `github_apps` (the GitHub App of each GitHub host, with encrypted credentials), `github_installations` (the installations of a GitHub App, one organization for each), `github_webhook_deliveries` (the GitHub webhook deliveries of the last 7 days), `issue_tickets` (the tickets of an issue in GitHub, Linear, Shortcut or Jira, unique for each issue, provider and canonical reference), `organization_integrations` (the Linear key, the Shortcut token or the Jira account of an organization, encrypted, unique for each organization and provider), `issue_suspect_commits` (up to 3 suspect commits of an issue, from the GitHub API), `issue_suspect_lookups` (the state of the last suspect commit lookup of an issue), `issue_commit_references` (the commits whose message names an issue in a fix reference, unique for each issue and commit), `deploy_commit_scans` (the scan state of each deploy with a commit, for resolve by commit), and the Laravel tables (`sessions`, `cache`, `jobs`, and the others). The migrations in `database/migrations` describe them. The foreign keys of `issue_suspect_commits.issue_id`, `issue_suspect_lookups.issue_id` and `issue_commit_references.issue_id` delete the rows with the issue. The foreign key of `deploy_commit_scans.deploy_id` deletes the row with the deploy. The ingest never reads `deploy_commit_scans`, so the scan state is not a column of `deploys`.

Rust and Laravel both write `search_backfill` (the position of the job that adds the old events to `issue_terms`, and the newest event of the search). Rust sets `last_event_id` with each batch that stores an event.

These foreign keys set null on a delete, with an index for that delete: `issue_comments.user_id` (`issue_comments_user_id_index`), `organization_invitations.invited_by_user_id` (`organization_invitations_invited_by_user_id_index`), `github_apps.created_by_user_id`, `github_installations.created_by_user_id`, `issue_tickets.created_by_user_id`, `organization_integrations.created_by_user_id` and `project_repositories.github_installation_id`.
