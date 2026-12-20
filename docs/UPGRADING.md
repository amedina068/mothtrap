# Upgrade from an old version

This page gives the upgrade notes from v0.2.0 to v0.4.0, from v0.5 to v0.6, from v0.6 to v0.7, and from v0.7 to v0.8. For an upgrade from v0.4.0 to v0.5.0, read the "Upgrade" section of the [README](../README.md#upgrade).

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
