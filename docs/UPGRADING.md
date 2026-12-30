# Upgrade from an old version

This page gives the upgrade notes from v0.2.0 to v0.4.0, from v0.5 to v0.6, from v0.6 to v0.7, from v0.7 to v0.8, from v0.8 to v0.9, from v0.9 to v0.10, from v0.10 to v0.11, from v0.11 to v0.12, from v0.12 to v0.13, from v0.13 to v0.14, from v0.14 to v0.15, and from v0.15 to v0.16. For an upgrade from v0.4.0 to v0.5.0, read the "Upgrade" section of the [README](../README.md#upgrade).

To upgrade over more than one version, read each note from your version up to the new version. Back up the `/data` volume first (see [Backup](../README.md#backup)).

v0.5.0 renamed the image from `ghcr.io/amedina068/rustybar` to `ghcr.io/amedina068/mothtrap`. The old image stops at v0.4.0.

To upgrade from v0.2.0, read the v0.3.0 section of [CHANGELOG.md](../CHANGELOG.md) first. It gives the backup, the upgrade and the rollback steps.

To upgrade from v0.3.0, read the v0.3.1 section of [CHANGELOG.md](../CHANGELOG.md) first. The commands have new names, so scripts, cron lines and MCP configs that use an old name must change.

To upgrade from v0.3.1, read the "Changed" list in the v0.3.2 section of [CHANGELOG.md](../CHANGELOG.md) first. The Compose container has a new name, MCP tools refuse unknown arguments, and alert rules see the new level `critical`.

To upgrade from v0.3.2, read the v0.3.3 section of [CHANGELOG.md](../CHANGELOG.md). The upgrade changes each alert rule with the minimum level `fatal` to `critical`, so the rule fires for Rollbar `critical` events again.

To upgrade from v0.3.3, read the v0.3.4 section of [CHANGELOG.md](../CHANGELOG.md). A PHP 8.4 or later app no longer gets a new issue for a new vendor line or a new deploy folder. The existing issues keep their history, and the upgrade needs no data migration.

To upgrade from v0.3.4, read the v0.3.5 section of [CHANGELOG.md](../CHANGELOG.md). Upgrade now: v0.3.5 corrects a high severity advisory in the zstd decoder of the ingest (RUSTSEC-2026-0344). After the upgrade, run `doctor` and read the new `trusted_proxies` check. A password reset now revokes the API tokens of the user, and an email change needs the current password.

To upgrade from v0.3.5, read the v0.3.6 section of [CHANGELOG.md](../CHANGELOG.md). A restart on SQLite takes a few seconds, not about 13 seconds. The REST API and the MCP servers answer faster on Postgres under ingest load. Their rate limits now count in memory, so a restart sets the counts back to zero.

To upgrade from v0.3.6, read the v0.3.7 section of [CHANGELOG.md](../CHANGELOG.md). v0.3.7 corrects security faults in the ingest and the PII scrubber, and faults of the spool that lost accepted events. Before the upgrade, make sure that `MAIL_PORT`, `MOTHTRAP_API_RATE_LIMIT`, `AUTH_PASSWORD_TIMEOUT` and `MOTHTRAP_SPOOL_MAX_MB` have valid values. A value that is not valid now stops the start of the app.

To upgrade from v0.3.7 or from v0.4.0-beta.1, read the v0.4.0 section of [CHANGELOG.md](../CHANGELOG.md). Back up the database first, because a downgrade is not tested. The Sentry DSNs and the Rollbar tokens keep working, but they are deprecated. Each existing project gets a server key and a browser key. Rotate the server key on the Keys page to get a key that an app can use. Before a downgrade to v0.3.7, let the spool drain.

## From v0.5 to v0.6

Back up the `/data` volume first. The upgrade adds migrations, and a downgrade is not tested. Before a downgrade to v0.5, let the spool drain, because v0.5 drops the spool records of deploys.

- **JavaScript grouping.** After the first upload of source maps, the grouping reads the original frames, not the minified frames. Thus the events from before the first upload stay in their old issue, and the new events of the same error make a new issue. Upload the maps before the deploy of each build. Resolve the old issue when the new issue appears.
- **The releases page.** Each version on the releases page now links to the new release page. The release page shows the commit, the deploys and the source maps of the release.
- **The token ability `releases:write`.** A source map upload needs an API token with the new ability `releases:write`. It also gives `releases:read`. Make a new token for the CI job: `docker exec mothtrap mothtrap token:create --name=ci --abilities=releases:write`.
- **Protocol 1.2 for deploys.** The ingest speaks protocol 1.2. It adds the `deploy` item. The SDKs of protocol 1.1 keep working with no change. Only a server key can send a deploy.
- **Short issue ids.** Each issue has a short id, for example `MOTH-48213`. To use another prefix, set `MOTHTRAP_ISSUE_PREFIX` before the upgrade. A value that is not valid stops the start of the app.
- **Resolve by commit.** The deploy scan skips each deploy that the server got more than 24 hours before. Thus the first scan after the upgrade resolves nothing with old commits.
- **New variables.** `MOTHTRAP_ISSUE_PREFIX`, `MOTHTRAP_SOURCE_MAP_DIR`, `MOTHTRAP_SOURCE_MAP_PROJECT_MB` and `MOTHTRAP_SOURCE_MAP_CACHE_MB`. [INSTALL.md](../INSTALL.md#app-variables) gives their defaults.
- **GitHub and Linear.** The integrations are new and need no change to an existing instance. The GitHub webhook needs a public `APP_URL`. Read [docs/integrations/github.md](integrations/github.md) and [docs/integrations/linear.md](integrations/linear.md).

Read the v0.6.0 section of [CHANGELOG.md](../CHANGELOG.md) for the full list.

## From v0.6 to v0.7

v0.7.0 has no breaking change. It adds no migration and no app variable, and the database and the spool format do not change. Back up the `/data` volume first, as for each upgrade.

- **The `Mothtrap-Version` header.** Each answer of `/api/v1` has the new header `Mothtrap-Version` with the server version. The JSON bodies of the existing routes do not change. A client that does not read the header needs no change.
- **New API routes.** `GET /api/v1/me` and `POST /api/v1/projects/{project}/releases/{version}/deploys` are new. The existing routes do not change. To record a deploy with the REST route, use an API token with `releases:write`. The `deploy` item of the ingest with the server key keeps working.
- **The API tokens page.** The page `/settings/tokens` makes product tokens. The existing tokens keep working. `docker exec mothtrap mothtrap token:create` works as before.
- **The installer.** To upgrade, run `install.sh` again, as before. In localhost mode and in proxy mode, the upgrade now keeps the host port of the old container. To use another port, set `MOTHTRAP_HTTP_PORT`. An install with the bundled Caddy on ports 80 and 443 does not change.
- **`APP_URL` from the env file.** If the file of `--env-file` sets `APP_URL`, this value now wins in localhost mode on each port. Before, a port other than 8080 replaced it with `http://localhost:<port>`. Make sure that the `APP_URL` of the file is correct before the upgrade.
- **The `trusted_proxies` check.** `doctor` no longer warns about a trusted proxy that sends no `X-Forwarded-For`. A warning that v0.6.0 recorded can stay in the check for up to one day after the upgrade.
- **The token name in the docs.** The docs now use `MOTHTRAP_TOKEN` for the API token. The server does not read `MOTHTRAP_API_TOKEN`, so a CI job that uses the old name in its own script keeps working.

Read the v0.7.0 section of [CHANGELOG.md](../CHANGELOG.md) for the full list.

## From v0.7 to v0.8

v0.8.0 has no breaking change. It adds no app variable, and the spool format does not change. Back up the `/data` volume first, as for each upgrade. A downgrade is not tested.

- **One new migration.** `create_device_authorizations_table` creates the new table `device_authorizations` and changes no existing table. The ingest does not read the table, so `EXPECTED_MIGRATION` does not change and the ingest does not wait for this migration.
- **Device login routes.** `POST /api/v1/auth/device` and `POST /api/v1/auth/token` are new. They need no token. Each client address can start 10 device logins a minute and send 60 polls a minute. If a reverse proxy on the host sends the requests to Mothtrap, set `TRUSTED_PROXIES`. Without it, all clients share the limits of the proxy address. The installer sets it in proxy mode.
- **The device page.** The new page `/device` approves a device login. It needs a signed-in user with a verified email and a recent password confirmation. The proxy configs of the installer send each path to Mothtrap, so they need no change.
- **Slugs and short ids in paths.** Each `{project}` path segment of `/api/v1` now also takes the slug or `organization-slug%2Fproject-slug`. Each `{issue}` segment also takes the short id, for example `MOTH-48213`. A client that sends the numeric ids gets the same answers as before. A value of digits is always an id. Before, a value that is not a number answered `404`. Now it can find a project or an issue.
- **A new `409` answer.** A `{project}` route answers `409` for a slug that two or more organizations of the token user have. The `message` lists each `organization-slug/project-slug`. A client that sends only ids never gets `409`.
- **Apache and `%2F`.** The Apache config of the v0.8.0 installer has `AllowEncodedSlashes NoDecode`, and `nocanon` at the end of the `ProxyPass /` line. Without them, Apache answers `404` to each path with `%2F` before the request gets to Mothtrap. The `organization-slug%2Fproject-slug` form and a release version with a slash have `%2F`. An Apache config from an earlier installer does not have these two lines. Add them by hand to the `VirtualHost`. Or run the installer again with `--proxy=apache`, install the new config and run the `certbot` command again. certbot keeps its TLS copy of the virtual host in `mothtrap-le-ssl.conf`, and the new config does not change this copy. Add the two lines to the TLS copy too. The id and the slug forms work with no change. nginx and Caddy need no change.
- **Assign by email.** `PATCH /api/v1/issues/{issue}` takes the new field `assignee_email`. A request without it works as before. The MCP tool `assign-issue` now finds the `assignee_email` member in any case. Before, an email with uppercase letters found no member.
- **Password reset.** A password reset now also denies each approved device login of the user that has no token yet. The next poll of the CLI gets `access_denied`. As before, the reset revokes each API token of the user.

Read the v0.8.0 section of [CHANGELOG.md](../CHANGELOG.md) for the full list.

## From v0.8 to v0.9

v0.9.0 removes the support for the Sentry and Rollbar SDKs. This is a breaking change. The only ingest route is `POST /api/ingest/v1/batch` (`docs/ingest-v1.md`). v0.9.0 adds no migration and no app variable. A downgrade is not tested.

CAUTION: Move each app to a Mothtrap SDK before the upgrade. After the upgrade, Mothtrap refuses the events of a Sentry or Rollbar SDK with `404`.

Do these steps before the upgrade:

1. On the v0.8.0 server, run `docker exec mothtrap mothtrap doctor --json`.
2. If the `legacy_protocols` check is `warn`, read its `projects` list. These projects got Sentry or Rollbar payloads in the last 7 days.
   The check sees only the last 7 days. An app that sent no error in this time can still use a Sentry or Rollbar SDK. On the v0.8.0 server, the Keys page of each project shows the last use of each Sentry key and Rollbar token.
3. Move each app of these projects to a Mothtrap SDK.
4. Stop each Sentry and Rollbar SDK that sends to Mothtrap. Deploy each app without the old SDK.
5. Let the worker empty the spool. Run `docker exec mothtrap curl -fsS http://127.0.0.1:8080/healthz`, and wait until `ingest.spool.pending_events` is `0`.
6. Back up the `/data` volume (see [Backup](../README.md#backup)).
7. Remove `MOTHTRAP_LEGACY_SUNSET` and `RUSTYBAR_LEGACY_SUNSET` from the environment and from the file of `--env-file`.
8. Upgrade as for each version: run the installer again, or pull the image and start a new container with the same volume.

What changes:

- **The removed routes.** `/api/{project_id}/envelope/`, `/api/{project_id}/store/`, `/api/1/item/`, `/api/1/items/` and `/api/1/deploy/` are gone. A request to one of them gets the normal `404` of the app. The answers have no `Deprecation`, `Sunset` or `Link` header.
- **The variable `MOTHTRAP_LEGACY_SUNSET`.** v0.9.0 does not read it. If it is still set, the server ignores it.
- **The spool.** The v0.9.0 worker drops a spool record that v0.8.0 wrote for a Sentry or Rollbar route. The record counts as an invalid event. Steps 4 and 5 prevent this loss.
- **The old issues and events.** The events and issues of Sentry or Rollbar origin stay, and the dashboard shows them as before. Their payload keeps `source.protocol` = `sentry` or `rollbar`. The same error from a Mothtrap SDK can make a new issue. An old Rollbar issue that occurs again from a Mothtrap SDK makes a new issue. v0.9.0 removed the grouping bridge.
- **The issues with a fingerprint of v0.3.3.** v0.9.0 removed the closure fallback. The issue lookup is the fingerprint, then the secondary hash. The next event of an issue that still has a fingerprint of v0.3.3 makes a new issue.
- **The old keys.** The rows of `project_keys` with `kind` = `sentry` or `rollbar` stay in the database. They open no route. The dashboard, the REST API, the MCP servers and the CLI do not show them. The Keys page cannot add them.
- **The dashboard.** The legacy SDK notice, the "Legacy SDK" badge and the Sentry and Rollbar setup snippets are gone.
- **The JSON of the clients.** The project `connection` object of the REST API, the MCP tools and the CLI JSON loses `dsn` and `rollbar`. It keeps `id`, `name`, `slug`, `mothtrap` and `rustybar`. A key object loses `dsn`. A key list shows only the Mothtrap keys. If a client reads `dsn` or `rollbar`, change the client before the upgrade. The client CLI `mothtrap-cli` v0.2.0 works with no change. Its `projects show` command prints "-" for "Sentry DSN" and "Rollbar token".
- **The CLI.** `install` and `project:create` do not accept `--legacy-keys`. If a script uses the flag, remove it before the upgrade. `project:keys` does not print the Rollbar endpoints. `doctor` has no `legacy_protocols` check.
- **The database.** No migration runs. No table or column is dropped, and `EXPECTED_MIGRATION` does not change.
- **Node.js and Python.** Move a Node.js app to `@mothtrap/node` and a Python app to the `mothtrap` package. The README of each SDK gives the steps.
- **Python in-app frames.** The in-app rule knows more Python library paths, for example the paths of pyenv, uv, Homebrew, conda and Windows. An error of a Python app can make a new issue. This occurs only when the SDK sent no `in_app`, and a frame is in a library path that the old rule did not know, for example `~/.pyenv/versions/3.12.4/lib/python3.12/`.
- **Protocol 1.3.** The ingest speaks protocol 1.3. It adds optional fields to the `mechanism` of an exception for linked exceptions and exception groups. The SDKs of protocol 1.2 keep working with no change. The grouping does not change.

Read the v0.9.0 section of [CHANGELOG.md](../CHANGELOG.md) for the full list.

## From v0.9 to v0.10

Back up the `/data` volume first. The section 0.10.0 of [CHANGELOG.md](../CHANGELOG.md) has all the changes.

### The database

- **A longer first start.** On a large database, the first start after the upgrade takes longer. One migration builds two indexes of `events` and removes four indexes. With 500,000 events, the new indexes used 10 to 18 seconds of processor time on SQLite on a fast computer. Do not stop the container while it runs. If it stops, the next start runs the migration again.
- **Foreign keys on SQLite.** `mothtrap migrate` does not check all the foreign keys of the database after each migration. A row with no parent from before does not stop the upgrade. The server and the workers keep the foreign keys on.
- **Disk writes on SQLite.** Each commit goes to the disk before it returns (`PRAGMA synchronous = FULL`), so a power loss does not lose stored events. It can still lose the counts of repeated events from the last 2 seconds. On a slow disk, a write takes longer.
- **Postgres.** The migration builds and removes the indexes with `CONCURRENTLY`. It does not stop the writes of a server that still runs.
- **Disk space.** The migration needs free space for the new indexes while the old indexes exist. With 500,000 events, this was less than 100 MB.
- **Event cursors.** A cursor of `GET /api/v1/issues/{issue}/events` from before the upgrade is not valid after it. Start again from the first page.

### The issues and the PII rules

The rules that put events into issues are new. There is nothing to configure, and the old issues continue. `docs/event-model.md`, "Grouping", gives the rules.

- **The old issues.** The next event of an old error goes to its old issue. The issue keeps its id, status, mute, comments, assignee, count and links. It takes the title and the culprit of that event. An event of a browser key changes no title and no culprit, because each visitor of the page can read the key.
- **An old issue with two causes.** The first cause that comes keeps the issue. The other cause makes a new issue with its alert.
- **Some old issues with one cause.** The new rules can join them. Then one of them gets the new events, and the others get no more events. Resolve the others.
- **More issues than before.** Two services on two ports of one host, two exit codes, two HTTP statuses, two routes with functions that have no name, and two jobs that fail in the framework no longer share an issue.
- **Fewer issues than before.** Another long id, URL path, email, duration or value of an SQL query in a message does not make a new issue. Some ids, mostly short ones, can still make their own issue, for example `ord_abXkQp` or `K7QX2MPA`.
- **New PII rules.** The server now filters events with the rules of the newest SDKs. The new rules apply to new events only. The stored events do not change.
- **An old error with no exception, or with an exception that has no stack trace, can make a new issue one time.** The scrubber runs before the grouping, and such an event groups by its message. An example is a message that the app sends with `captureMessage`, also when the SDK adds a stack trace to it. If a new PII rule changes that message, Mothtrap does not find the old issue, and the next event opens a new issue. An exception with a frame of the app or of a library keeps its old issue. These forms of a message change:

  | Message | Before | After |
  |---|---|---|
  | `{"password":["The password field is required."]}` | no change | `{"password":"[Filtered]"}` |
  | `dup key: { token: "abc" }` | no change | `dup key: { token: "[Filtered]" }` |
  | `{'password': ['This password is too short.']}` | no change | `{'password': '[Filtered]'}` |
  | `{"code":10003}` | no change | `{"code":"[Filtered]"}` |
  | ``update `users` set `session_id` = 5`` | no change | ``update `users` set `session_id` = [Filtered]`` |
  | `Invalid session: 'x'` | no change | `Invalid session: '[Filtered]'` |
  | `signature: "foo(int)"` | no change | `signature: "[Filtered]"` |
  | `Key (session_id)=(5) is not present` | no change | `Key (session_id)=([Filtered]) is not present` |
  | `prompt_tokens=5 completion_tokens=7` | `prompt_tokens=[Filtered] completion_tokens=[Filtered]` | no change |

  A message with a secret in one of the new forms also changes, for example `password: 'x'`, `password: abc123` or `url='https://a.test/?token=x'`. In JSON text, `code` with 3 or fewer digits stays, for example `{"code":404}`. A longer number can be a code of one use from an SMS, so it does not stay. A message with `password=?`, `session=true` or `key=null` keeps its value now.
- **What to do.** If a new issue has the same error as an old issue, resolve the old issue. An alert rule "A new issue" can send one alert for each of these errors. If the old issue is muted, the new one is not, so mute it again.
- **A key that you need.** If the server filters a key that has no secret, open **Advanced** on the settings page of the project and add the key to **Allowed keys**. For a form or a URL, write the full name, for example `user[token_type]`. The change applies to new events.
- **A downgrade to v0.9.2.** v0.9.2 does not know the new rules. Each error that had an event after the upgrade makes a new issue with its alert. If the old issue is muted, the new one is not. The new issues stay after the next upgrade.

## From v0.10 to v0.11

Back up the `/data` volume first, as for each upgrade. The section 0.11.0 of [CHANGELOG.md](../CHANGELOG.md) has all the changes. The upgrade adds four migrations, and they run in this order:

1. `2026_12_24_000300_add_regressions_rules` adds the alert rule "Regressions" to the projects. It adds rows only.
2. `2026_12_24_000400_add_hide_emails` adds the column `projects.hide_emails` with the default false. It changes no old row.
3. `2026_12_25_000100_add_event_clients` adds the columns `browser`, `os` and `device` to `events`, and the table `issue_clients`. It changes no old row. On SQLite, it also builds a new index of `events` and removes the old one. For 3,000,000 events, 4.7 GB, this took 18 seconds on a laptop, and the file grew by 0.1 GB. On Postgres, it builds no index of `events`, so it is fast on a large table. The ingest waits for this migration and keeps the new events in the spool.

A downgrade to v0.10 is not tested. The new alert rules stay and continue to work. v0.10 does not read the new columns and the new table.

### The PII rules

- **Email addresses now stay.** An address in a message, a context or a request body tells who has the error. The address can also show in the title of a new issue, and thus in an alert or a ticket. To remove the addresses as before, open the settings page of the project and turn on **Hide email addresses**. If a project must never store an address, turn on the switch directly after the upgrade. The switch does not change the stored events. The switch also removes the addresses in the names of keys and in `transaction`, `logger` and `server_name`. It also removes them in the type of an exception. v0.10 kept these addresses.
- **The cause of an error stays.** `code`, `key`, `auth_provider`, `authenticated: true`, `max_tokens` and `session_driver` now show in the data of an event. The fields of a `session` object also show. The messages of a validation also show. Passwords, tokens, keys, cookies and card numbers are filtered as before. If an app logs request data, for example in `post` or `body`, a `code` of 4 to 8 digits is also filtered. It can be a one-time code.
- **The issues stay the same.** The hash of an issue uses the message with the rules of v0.10.0. Thus each old error continues in its issue, and there is no step for you.
- **The tags have the PII rules.** A tag with a secret name, for example `api_key` or `session`, now has the value `[Filtered]`. The extra key words of the project also apply to the tags. If a filter or a saved link uses such a tag, change the name of the tag in the app.
- **Your own rules win.** The extra key words of a project filter as before. In the data of an event, they also filter the values `true` and `false`. To filter `code` or `key` again in all places, add the word. A key word matches each key that contains it, so `code` also matches `status_code`.
- **An old SDK filters first.** An SDK removes values before it sends an event. If a value is still `[Filtered]` after the upgrade, upgrade the SDK of the app when a version with the new rules is available.

### The browser, the system and the device

- **`client` in the answers.** The event in `GET /api/v1/issues/{issue}` and in `GET /api/v1/projects/{project}/events/{event}` has the new key `client` with `browser`, `os` and `device`. The event of the MCP tools `get-issue` and `get-event` has it too. A list of events does not have it. An old event also has the key.
- **The user agent of a browser event.** If an event of a browser key has no `User-Agent` header, the server now stores the header of the HTTP call. To store no user agent, add the key word `user-agent` to the PII rules of the project. Then the value is `[Filtered]`.
- **At most 200 tags.** The server stores at most 200 tags of an event, and `contexts.mothtrap.tags_omitted` has the number of the others. If an app sends more tags, put the data in `extra`. The events that you have keep their tags, and the filter finds them. The issue page and the answers show at most 100 tag keys of an issue, and `omitted_tags` has the number of the others.
- **At most 50,000 values.** The server stores at most 50,000 values of the free data of an event, for example of `extra` and of the local variables. In a larger event, each list and object keeps its first items and says how many it lost. `contexts.mothtrap.values_omitted` has the number of lost values, and `omitted_values` in the answers includes it. A large real event has about 7,000 values. The events that you have do not change.
- **The filters `browser:Chrome`, `os:iOS` and `device:iPhone`.** They find the new events. An old event has no value in the filter or in the tag summary, but `client` on its page shows the values.

### Alerts

- **A new rule, and more alerts.** The migration `2026_12_24_000300_add_regressions_rules` adds the alert rule "Regressions" to a project. The rule sends an alert when a resolved issue comes back. It uses the channels of the "New issues" rule. If "New issues" has no channel, the new rule has none, and the pages of the project say that no one gets its alerts.
- **Which projects get the rule.** A project gets it when its rule "New issues" is active and has its first name, trigger, cooldown, environment and level, and when the project has no rule for regressions. If a person changed, paused or deleted "New issues", the project does not change.
- **The limit holds regressions too.** Each rule sends at most 10 alerts one by one in 5 minutes. Before, each regression sent its own alert. Now the rule holds the others, and one message has their count, the most severe issues and a link to the issue list. The rules "New issues" and "Regressions" have separate limits.
- **A new channel.** A new channel joins each alert rule that has no channel that works. A paused channel does not work, and an email channel does not work on a server that sends no email. Before, a person had to add the channel to each rule. A rule with a channel that works does not change. A channel that a person adds in the setup guide or on the alert rules of a project joins only the rules of this project.
- **A new project.** A new project has the rules "New issues" and "Regressions", with the channels that these rules use in each other project. A paused rule, and a rule with an environment or a minimum level, do not count. If the other projects have no common channel, the new project has none, and its setup guide asks for one. If no other project has a channel that works, the new project uses all the channels of the organization that work.
- **Forgot password.** If the server does not send email, the page shows the command that makes a reset link, and it sends nothing.

### MCP servers

These changes are for the clients of the MCP servers.

- **The first key.** An answer with text from an app has the key `notice` before the other keys. If a client reads the keys by name, it needs no change.
- **`assign-issue`.** To remove the assignee, send `assignee_id` with the value `null`. A call with no assignee, or with only a null or empty `assignee_email`, is now an error.
- **The project slug.** If two of your organizations have a project with the same slug, send `organization-slug/project-slug` or the id. The slug alone gives the error `ambiguous_project`.
- **The long texts.** A title, a culprit or a message in a list has at most 300 characters. To read the full text, call `get-issue` or `get-event`.
- **The summary of an event.** `get-issue` and `get-event` give at most 24,000 characters. If a client reads `raw_frames`, `vars`, all the breadcrumbs, or the headers, the cookies, the query, the body or the `env` of the request, call the tool with `section`. Then call it with `offset` set to `next_offset` until `next_offset` is `null`. A key that is not in the answer is in `omitted`.
- **The code locations.** An entry of `code_locations` has no `abs_path` and no `module`. It has `context_line` only when its frame is not in the answer. If a client reads them, read the frame that `exception` and `index` name: `exception` is the key `exception` of an entry of `exceptions`, and `index` is the key `index` of its frame. The list also has the frames of the cause exceptions.
- **The file paths.** If a client puts a path in a shell command, read the keys of its location or its frame. If it has `path_note`, put the path in single quotes. In PowerShell, also use `-LiteralPath`. If it has `path_warning`, do not use the path. `cmd.exe` has no single quotes, so do not use a path with `path_note` there.
- **The token of `mcp:connect --token=new`.** The new token cannot change a project or write a release. The tokens that you have do not change. If a script needs the other abilities, use `token:create --abilities=<list>`.

## From v0.11 to v0.12

CAUTION: Make the backup of [Backup](../README.md#backup) before the upgrade. The installer makes no backup. After an upload of source maps with no release, v0.11 cannot read the table `source_maps`. A return to v0.11 then needs this backup.

The upgrade adds six migrations, and they run in this order:

1. `2026_12_26_000100_add_mute_conditions_to_issues_table` adds five empty columns to `issues`.
2. `2026_12_26_000200_add_deleted_at_to_issues_table` adds the empty column `issues.deleted_at` and a partial index. The index has no row at the start.
3. `2026_12_26_000300_create_discarded_groups_table` creates an empty table.
4. `2026_12_26_000400_add_issues_deleted_at_to_projects_table` adds the empty column `projects.issues_deleted_at`.
5. `2026_12_27_000100_allow_source_maps_with_no_release` lets a source map have no release. On SQLite, it copies the table `source_maps`, which has one small row for each map. On Postgres, it changes the column and adds an index that is empty at first. If it cannot lock the table in 5 seconds, it stops and changes nothing. Then start the upgrade again.
6. `2026_12_28_000100_create_issue_search_tables` creates the table `issue_terms`, which is empty, and the table `search_backfill`.

The ingest waits for the migrations and keeps the new events in the spool. The migrations change no old row and do not touch `events`, so they are fast on a database with millions of events. A downgrade to v0.11 is not tested. If you deleted an issue less than one hour ago, wait until its events are gone before a downgrade. v0.11 does not know the status `deleted`.

### Source maps

- **Source maps with no release.** An event of protocol 1.4 finds its map by the debug ID of the file. The plugin `@mothtrap/vite` uploads the maps in each build. The uploads with a release continue to work, and there is no step for you.
- **The daily prune keeps the maps longer.** A map stays for 90 days or more after its last use, and the days end at the newest build of the project. A project can thus use more disk space, up to `MOTHTRAP_SOURCE_MAP_PROJECT_MB`.
- **A full project.** An upload now removes the oldest maps with no release to make room. It never removes a map of a release. If there is still no room, the upload gets `422`, as before.
- **A limit for one event.** For one event, the ingest uses at most 50 MB of source maps. The first map always parses. The issue page says when some frames stay minified because of this limit.
- **The code of a bundler.** A frame in the helper code of Vite 8 or Rolldown is no longer code of the app. This can change the group of an error only for browser apps that have such a frame. An app that you build with Vite 8 and that uses `import()` is the usual case. The issues and the events that you have do not change.
  - Most errors stay in their issue, because the next event finds it by all its frames.
  - An error whose only app frames were in the files `preload-helper`, `modulepreload-polyfill` or `rolldown-runtime` of a build opens a new issue one time.
  - If a build after the upgrade moves the helper code to another file, or gives it another short name, an error with an older issue opens a new issue one time. After that, such a build does not change the issue.
  - The rule finds the helper code in all builds only when the source maps have debug IDs. The plugin `@mothtrap/vite` adds them.

### Issue search

- **Old errors come in after the start.** A job reads the events that you have, the newest first, and adds their users and URLs to the search. On SQLite, it also adds their tags. The app and the ingest work during the job. In a test with 5 million events, the job read about 400 events per second, so it needs some hours for a database of this size. The issue list shows the percent until the job ends. The job needs the queue worker and the scheduler.
- **More than one server.** If more than one server uses the same database, stop all of them before the upgrade. The search does not find the events that v0.11 writes at the same time as v0.12.
- **A return to v0.11.** v0.11 does not write the search. If you return to v0.11 and then upgrade again, each start of the server finds the events of that time, and the job adds them.
- **Disk space.** The table `issue_terms` has one row for each distinct user and path of an issue, and on SQLite for each tag value. In a test with 5 million events and 30 million tags on SQLite, it used about 2.5 GB of a database of 10 GB.
- **More users.** An app that sends only `username` or `email` for a user showed `0` users. The new events count these users, and the job counts them for the old events.
- **The REST API.** `GET /api/v1/projects/{project}/issues` now answers `422` for a query parameter that it does not have. Before, it ignored the parameter.
- **Limits of one issue.** An issue keeps at most 100 environments and 1,000 releases for the filters. At 1,000 releases, the issue keeps its oldest 500, and of the newer ones the oldest goes first. A deploy or a source map always keeps a release.

### Mute, delete and discard

- **More alerts.** When a mute with a time ends, the rules "A resolved issue comes back" send an alert. Before, the issue came back with no message. This also applies to the mutes that you have. An issue that a person muted with no end stays muted.
- **The "Mute" button.** One click now mutes the issue until it gets clearly worse. Before, the button opened a menu. The menu is now beside the button, and "Until I unmute it" is its last item.
- **The REST API.** `{"status": "muted"}` alone still mutes with no end. To mute as the button does, also send `"mute_condition": "worse"`.
- **The token ability `issues:delete`.** The new REST routes that delete an issue and stop a discard need this new ability. Your tokens with a list of abilities do not get it, so an agent or a script cannot delete with them. A token with no list of abilities (`*`) gets it. A new token has it only if you select it on the page **API tokens** or name it in `token:create --abilities`. The tokens of `install --with-token`, of `mcp:connect --token=new` and of the device login of the CLI do not have it.
- **The `issue.regression` webhook.** For an issue whose mute ended, `data` has `mute` with `condition`, `count` and `muted_at`. If a client reads `issue.regression` as "a fix did not work", ignore the messages that have `data.mute`.

### Email

Mothtrap no longer sends with SMTP. If `MAIL_MAILER` is `smtp` or `failover`, change the mailer to Amazon SES or Resend. See [Set up email](../README.md#set-up-email) for the variables. Until the change, the instance takes events, but the emails do not leave the server. The Channels page and `mothtrap doctor` show a warning.

### API tokens

- **`projects:write` gives more power.** A token with `projects:write` can now also create, change and delete the alert rules of a project. The user of the token must be an admin or an owner. If a token must not do this, make a new token without `projects:write` and revoke the old one.
- **`projects:read` shows more.** A token with `projects:read` can now read the names, ids and roles of the members, the alert rules, and the channels with no secret. An email channel shows its address, as the dashboard does.
- **The token of `mcp:connect --token=new`.** It does not have `projects:write`, so it cannot use `create-alert-rule`.

### MCP

If you added Mothtrap to Claude Code before this version, the server is only in the folder where you ran the command. To use it in all your folders:

1. In the old folder, run `claude mcp remove mothtrap`.
2. Open **Account**, then **AI agents (MCP)**, and do the steps.

Codex and Cursor need no change. A config that has the name `MOTHTRAP_TOKEN` continues to work.

The tools have new arguments and fields. The calls that you have continue to work.

- `list-issues` takes `user`, `url`, `assignee`, `seen`, `from` and `to`, with the values of the REST API. After the upgrade, a job adds the old events to the search. Until it ends, a search by `user`, `url` or `tag` has `meta.indexing`, the percent of the old events in the search. An empty list is then not final.
- `mute-issue` takes `mute_condition` and `mute_count`. A call with only `issue_id` still mutes with no end.
- The `health` of `get-project` and of `GET /api/v1/projects/{project}/health` has the new field `discarded`.

If a script uses the output of `mcp:connect` or `install --with-token`, change the script:

- The commands for Codex, Cursor and other agents have the variables `MOTHTRAP_CODEX_TOKEN`, `MOTHTRAP_CURSOR_TOKEN` and `MOTHTRAP_AGENT_TOKEN`. Set the variable that the field `token_env` names. For `connect.codex` of the install command, run `connect.codex_env` first.
- The text output has other comment lines, and it starts the admin server in its own Claude Code session. In the JSON output, the old fields stay, and the fields `note`, `save_env`, `admin.claude_session` and `admin.warning` are new.

### A generated API client

The OpenAPI document had some wrong types. If you generated a client from it, generate the client again. The answers of the server keep their types.

### Settings, passwords and doctor

- **Project settings.** The retention, the limits and the PII rules are now in **Advanced** on the settings page of the project. The values do not change.
- **Passwords.** A new password needs 12 characters or more. The app refuses a common password, for example `password1234`, and the email of the account. The passwords that you have continue to work.
- **`doctor`.** The `mail` check is `ok` when the server has no mailer and no active email channel. If a script expects `warn` there, change the script. A `trusted_proxies` warning that v0.11 recorded goes away with the upgrade.
- **The nginx config.** The new config of the installer also sends `X-Real-IP`. With an http `APP_URL`, `doctor` finds nginx only by this header. A config that you have continues to work. To add the header, put `proxy_set_header X-Real-IP $remote_addr;` in the `location` block.

## From v0.12 to v0.13

v0.13.0 has no breaking change. It adds no app variable, and the spool format does not change. Back up the `/data` volume first, as for each upgrade. A downgrade is not tested.

- **One new migration.** `create_alert_incidents_table` creates the new tables `alert_incidents` and `alert_incident_closes` for the PagerDuty channel and changes no existing table. The new tables are empty, so the size of your database does not matter. The ingest does not read the tables, so `EXPECTED_MIGRATION` does not change and the ingest does not wait for this migration.
- **PagerDuty channels before a downgrade.** v0.12 does not know the type `pagerduty`. Before a downgrade, delete each PagerDuty channel.

## From v0.13 to v0.14

v0.14.0 has no breaking change in the ingest, the REST API or MCP. The SDKs that you have continue to work, and the spool format does not change. You can set the new `OIDC_*` variables, but no new variable is necessary.

The upgrade adds one migration. It makes the empty table `user_identities` for single sign-on and changes no old row, so the size of your database does not matter.

Before the upgrade:

1. Back up the data. The steps for Docker Compose are below. For `docker run` and the installer, read [Backup](../README.md#backup).
2. If your env file has a line with `ASSET_URL`, remove the line. Until now it had no effect. With v0.14, the pages then load with no scripts and no styles.

### Upgrade with Docker Compose

These steps are for `docker-compose.image.yml`. Run each command in the folder of the stack. While the container is stopped, the SDKs cannot send events.

1. Stop the app:

```bash
docker compose -f docker-compose.image.yml stop web
```

2. Back up the `/data` volume. Compose puts the name of the folder before the name of the volume, so this command reads the volume from the container. If `MOTHTRAP_CONTAINER` has a value, use it in place of `mothtrap`.

```bash
docker run --rm --volumes-from mothtrap -v "$PWD":/backup alpine \
  tar czf /backup/mothtrap-0.13.tar.gz -C /data .
```

3. If you use the `postgres` profile, also back up the database:

```bash
docker compose -f docker-compose.image.yml exec -T postgres \
  sh -c 'pg_dump -Fc -U "$POSTGRES_USER" "$POSTGRES_DB"' > mothtrap-0.13.dump
```

4. If `.env` has `MOTHTRAP_VERSION`, change its value to `0.14.0`.
5. Get the new image and start it:

```bash
docker compose -f docker-compose.image.yml pull web
docker compose -f docker-compose.image.yml up -d
```

6. Run `docker exec mothtrap mothtrap doctor`. The check `migrations` must say that all migrations ran.

If you built the image from the source code, get the code of the tag `v0.14.0`. Then run `docker compose up -d --build` in step 5, and remove `-f docker-compose.image.yml` from the other commands.

### Return to v0.13.0

v0.13.0 starts on a database that v0.14.0 used, on SQLite and on Postgres. Set `MOTHTRAP_VERSION=0.13.0` and start the container again. The table `user_identities` stays, and v0.13.0 does not read it. These things change:

- An error of an inline script that v0.14.0 put in one issue can make a new issue for each page again.
- v0.13.0 has no single sign-on. A person with no password must use **Forgot password**, or you run `user:password` for the person.
- Some people must sign in again.

To get the state from before the upgrade, use the backup. You then lose the events and the changes from after the backup.

1. Set `MOTHTRAP_VERSION=0.13.0` in `.env`, and stop the app as in step 1 of the upgrade.
2. Put the files of the backup in the volume. **CAUTION: This command deletes the present data of the volume first.**

```bash
docker run --rm --volumes-from mothtrap -v "$PWD":/backup:ro alpine \
  sh -c 'tar tzf /backup/mothtrap-0.13.tar.gz > /dev/null && find /data -mindepth 1 -delete && tar xzf /backup/mothtrap-0.13.tar.gz -C /data'
```

3. If you use the `postgres` profile, also put back the database. **CAUTION: This command deletes the present database first.**

```bash
docker compose -f docker-compose.image.yml exec -T postgres \
  sh -c 'dropdb -U "$POSTGRES_USER" "$POSTGRES_DB" && createdb -U "$POSTGRES_USER" "$POSTGRES_DB" && pg_restore -U "$POSTGRES_USER" -d "$POSTGRES_DB"' \
  < mothtrap-0.13.dump
```

4. Start the app: `docker compose -f docker-compose.image.yml up -d`.

### Errors of inline scripts

An error of a `<script>` in the HTML of a page made one issue for each page. Now all the pages have one issue. The other errors keep their issues.

- **No step is necessary.** The next event takes the issue of its page. This issue keeps its number, status, mute, comments and counts. The events of the other pages then go to it.
- **The old issues of the other pages stay.** They get no more events while the first issue exists. Resolve them, or delete them.
- **A new issue is possible.** If the first event is from a page that had no issue, it makes a new issue. The rules for new issues then send an alert.
- **A discard stays for its page only.** To discard the error for all the pages, discard the issue that gets the events now.

### Private keys that are already stored

v0.13.0 and older versions filtered a private key with its END line. They stored some keys with no END line, for example an encrypted key or a PGP key that a size limit cut. v0.14 filters these keys in the new events. It does not change the events that are already stored.

1. Search the issue list for `PRIVATE KEY`. The search does not read the context of an event, so a key in the context does not show.
2. If you find a key, replace it where you use it. Do this first, because each member of the organization can read it.
3. Delete the issue. This deletes its events. The backups from before the delete still have the key.

### Logins and limits

- **Single sign-on.** It is off until you set the `OIDC_*` variables. Before you set them, read [Before you turn it on](sso.md#before-you-turn-it-on).
- **Remember me.** The "Remember me" cookie now has an expiry date inside it. A cookie from v0.13 has no date, so Mothtrap refuses it. The sessions of v0.13 keep working. When such a session ends, the person must sign in one time.
- **IPv6 limits.** The limits for sign-in, and for REST API requests with no valid token, now count one IPv6 network (`/64`) as one address. A request with a valid token counts for its user, as before. The limits for IPv4 do not change.

### Settings and queues

- **Queued mail.** The mail for a password reset and the notice to the old address keep their 3 tries, with waits of 10 s and 60 s.
- **`APP_LOCALE`.** Mothtrap is only in English. If an old env file sets `APP_LOCALE`, the line has no effect.
- **API tokens, two-factor codes, channels and queued jobs.** They keep working with no change.

## From v0.14 to v0.15

v0.15.0 has no breaking change in the ingest, the REST API or MCP. The SDKs that you have continue to work. It adds no app variable, and the spool format does not change.

The upgrade adds one migration. It adds the column `projects.is_restricted` and the empty table `project_team`, and changes no old row. The ingest waits for this migration.

Before the upgrade, back up the data. For `docker run` and the installer, read [Backup](../README.md#backup). For Docker Compose, do the steps of [Upgrade with Docker Compose](#upgrade-with-docker-compose) with these values: `0.15.0` for the new version, `0.14.0` for the old version, and `mothtrap-0.14` for the name of the backup files.

- **Access to projects by team.** After the upgrade, each member sees each project, as before. To limit a project, read [Restrict a project to some teams](../README.md#restrict-a-project-to-some-teams).
- **More errors of crawlers.** v0.14 stored the first error of Googlebot and dropped the others as duplicates. v0.15 stores each different error, so you can get new issues and alerts for errors that are not new. To ignore one of them, mute the issue.
- **Shortcut and Jira.** They are off until an owner or an admin connects them on the **Integrations** page. Read [docs/integrations/shortcut.md](integrations/shortcut.md) and [docs/integrations/jira.md](integrations/jira.md).

### Return to v0.14.0

v0.14.0 starts on a database that v0.15.0 used. We tested this on SQLite only. Set `MOTHTRAP_VERSION=0.14.0` and start the container again. These things change:

- **CAUTION: v0.14.0 does not know the restricted projects. Each member of the organization sees them again.** If a project is confidential, remove the members who must not see it from the organization before you return.
- The tickets of Shortcut and Jira stay on the issues as links. v0.14.0 cannot create new ones.
- v0.14.0 drops the errors of Googlebot as duplicates again.

To get the state from before the upgrade, use the backup, as in [Return to v0.13.0](#return-to-v0130). You then lose the events and the changes from after the backup.

Read the v0.15.0 section of [CHANGELOG.md](../CHANGELOG.md) for the full list.

## From v0.15 to v0.16

v0.16.0 has no breaking change in the ingest, the REST API or MCP. The SDKs that you have continue to work. It adds no migration and no app variable, and the spool format does not change.

Before the upgrade, back up the data. For `docker run` and the installer, read [Backup](../README.md#backup). For Docker Compose, do the steps of [Upgrade with Docker Compose](#upgrade-with-docker-compose) with these values: `0.16.0` for the new version, `0.15.2` for the old version, and `mothtrap-0.15` for the name of the backup files.

- **The Rust and Go SDKs.** Upgrade the server before you install [mothtrap-rust](https://github.com/amedina068/mothtrap-rust) or [mothtrap-go](https://github.com/amedina068/mothtrap-go). v0.15 accepts their events, but it can put different errors into one issue.
- **Events that you already send with the platform `rust` or `go`.** The grouping of these two platforms changes. The next event of such an error can make a new issue and an alert. The old issue keeps its events. Resolve it when the new issue appears. The events of the other platforms keep their issues.

### Return to v0.15.2

The upgrade changes no table. We did not test the return. Set `MOTHTRAP_VERSION=0.15.2` and start the container again. v0.15.2 then groups the events of Rust and Go with the old rules, so they can make new issues.

To get the state from before the upgrade, use the backup, as in [Return to v0.13.0](#return-to-v0130). You then lose the events and the changes from after the backup.

Read the v0.16.0 section of [CHANGELOG.md](../CHANGELOG.md) for the full list.
