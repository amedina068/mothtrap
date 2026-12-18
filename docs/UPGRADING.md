# Upgrade from an old version

This page gives the upgrade notes from v0.2.0 to v0.4.0. For an upgrade from v0.4.0 to v0.5.0, read the "Upgrade" section of the [README](../README.md#upgrade).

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
