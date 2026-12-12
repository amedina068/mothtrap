# rustybar

rustybar is a self-hosted error tracker. The official Sentry and Rollbar SDKs send errors to it. Laravel is the dashboard, the API and the MCP server. A Rust service in `ingest/` receives the events and writes them to the database.

## Read these files first

- [CONTRIBUTING.md](CONTRIBUTING.md) has the setup, the checks and the code rules. Obey them. This file does not copy them.
- [ARCHITECTURE.md](ARCHITECTURE.md) describes the parts and how they connect.
- [docs/schema.md](docs/schema.md) is the database contract between Laravel and the Rust ingest.
- [compat/README.md](compat/README.md) describes the SDK compat suite.

## Before you finish a change

- Run `composer check`. It runs Pint, PHPStan and the PHP tests, the same scripts as CI.
- If you change the Rust code, run the cargo commands of CONTRIBUTING.md.
- If you change the frontend, run the frontend checks of CONTRIBUTING.md.
- Do not add an error to `phpstan-baseline.neon`. Correct the code. The baseline only shrinks.
- Laravel owns every migration. If a migration changes a table that Rust reads or writes, change `EXPECTED_MIGRATION` in `ingest/crates/ingest-db/src/schema.rs`.
