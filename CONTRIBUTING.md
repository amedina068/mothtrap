# Contributing to rustybar

This guide tells you how to run rustybar on your computer, how to test a change, and which rules the code follows.

## Stack

- PHP 8.3 or later and Laravel 13. The Docker image uses PHP 8.4.
- Inertia 3, Vue 3.5, Tailwind CSS 4, Vite 8 and Wayfinder for the dashboard.
- Laravel Fortify for authentication.
- Rust 1.99.1 for the ingest (`ingest/`): an axum HTTP server, a spool on disk and a worker that writes to the database.
- PHPUnit 12 for the PHP tests. `cargo test` for the Rust tests.
- SQLite by default, and Postgres 17 as an option. MySQL is not supported.

[ARCHITECTURE.md](ARCHITECTURE.md) describes the parts. `docs/schema.md` is the database contract between Laravel and the Rust ingest.

## Local setup

1. Install PHP 8.3 or later with the `pdo_sqlite`, `pdo_pgsql` and `zip` extensions.
2. Install Composer and Node 24. The `.nvmrc` file names the Node version.
3. Install the dependencies, create `.env`, generate the key, run the migrations, and build the frontend:

   ```bash
   composer setup
   ```

4. Get the setup URL, and open it to create the owner account:

   ```bash
   php artisan rustybar:setup-url
   ```

   To create the owner in the terminal instead, run `php artisan rustybar:install`.

5. Start the app server, the queue worker, the log viewer, and Vite:

   ```bash
   composer dev
   ```

The local app has no ingest. To send events, build and run the Docker image: `docker build -t rustybar:local .`

## Tests

Run the PHP tests on SQLite:

```bash
php artisan test --compact
```

Run one file or one test:

```bash
php artisan test --compact tests/Feature/Instance/SetupPageTest.php
php artisan test --compact --filter=test_the_register_page_answers_404_after_the_owner_exists
```

Run the PHP tests on Postgres 17. Start Postgres in Docker on a free port, then give the `DB_*` values to the tests:

```bash
docker run -d --name rustybar-test-pg -p 55432:5432 \
  -e POSTGRES_DB=rustybar_test -e POSTGRES_USER=postgres -e POSTGRES_PASSWORD=postgres \
  postgres:17-alpine
DB_CONNECTION=pgsql DB_HOST=127.0.0.1 DB_PORT=55432 DB_DATABASE=rustybar_test \
  DB_USERNAME=postgres DB_PASSWORD=postgres php artisan test --compact
docker rm -f rustybar-test-pg
```

Run the Rust checks in Docker. You do not need Rust on your computer. The `rustybar-cargo-cache` volume keeps the downloads between runs:

```bash
docker run --rm -v "$PWD/ingest":/ingest -w /ingest \
  -v rustybar-cargo-cache:/usr/local/cargo/registry \
  rust:1.99.1-slim-trixie \
  sh -c 'rustup component add rustfmt clippy && cargo fmt --check && cargo clippy --all-targets -- -D warnings && cargo test'
```

`ingest/rust-toolchain.toml`, the `Dockerfile` and the CI use the same Rust version. If you change it, change all three.

## Code style and checks

Format the PHP code with Pint before you commit:

```bash
vendor/bin/pint --dirty
```

Run the PHP checks before you push. `composer check` runs Pint in test mode (`composer test:lint`), PHPStan (`composer analyse`) and the PHP tests (`composer test`). CI runs the same three scripts.

```bash
composer check
```

PHPStan reads `phpstan-baseline.neon`, a list of the errors that were in the code before PHPStan ran in CI. The baseline only shrinks:

- Do not add an error to the baseline. Correct the code.
- If you correct an error that the baseline lists, remove its entry. PHPStan fails when a baseline entry matches no error.

Check the frontend types, the lint and the format:

```bash
php artisan wayfinder:generate --with-form
npm run types
npm run lint:check
npm run format:check
```

CI runs Pint and PHPStan, the PHP tests on SQLite and on Postgres, the frontend checks and build, the Rust checks, the ingest on a migrated database, and the Docker build on each pull request.

## Coding agents

[Laravel Boost](https://laravel.com/docs/boost) gives coding agents the Laravel guidelines and an MCP server. Boost writes `AGENTS.md`. `CLAUDE.md` imports `AGENTS.md`. Do not edit the Boost block of `AGENTS.md` by hand:

1. Write the project rules for agents in `.ai/guidelines/rustybar.md`.
2. Run `php artisan boost:update` to write `AGENTS.md` again.

## The database contract

Laravel owns every migration. The Rust ingest never changes the schema.

- If a migration changes a table in `docs/schema.md`, change the document in the same pull request. `tests/Feature/Database/SchemaDocumentTest.php` compares the document with the database on SQLite and on Postgres.
- If the migration changes a table that Rust reads or writes, set `EXPECTED_MIGRATION` in `ingest/crates/ingest-db/src/schema.rs` to the name of the new migration.
- Do not write SQL for one database engine. The code must work on SQLite and on Postgres.

## The installer

If you change `install.sh`, run `tests/Unit/InstallScriptTest.php`. The test runs the installer with `--dry-run` against a fake `docker` command, and runs `shellcheck` on the host or in Docker.

- Keep all the code in functions. The last line calls `main`, so a partial download runs nothing.
- Before you open the pull request, run `bash install.sh --dry-run`.

If you change the install steps or a `rustybar:` command, also change `README.md` and `INSTALL.md`. `INSTALL.md` gives the steps to an AI agent, so each command and each JSON field in it must be correct.

## The SDK snippets

`resources/data/sdk-snippets.json` holds the setup snippets of the official Sentry and Rollbar SDKs. The first-run page of a project and `README.md` show the same text. After you change the file, write the README block again:

```bash
php scripts/sync-readme-snippets.php
```

`tests/Unit/SdkSnippetsTest.php` fails when the README and the data file are not the same.

## Rules for PHP code

- Do not add `declare(strict_types=1);`.
- Import each class with `use` at the top of the file. Do not write an inline fully-qualified name.
- Give each method a return type and a type for each parameter.
- Models list their mass-assignable columns with the `#[Fillable]` attribute. Validate input in the controller or in a FormRequest.
- Give a non-CRUD action its own invokable controller.
- A page of one organization must answer 404 to a user of another organization.
- Each `rustybar:` command accepts `--json`. With `--json`, stdout holds one JSON object. Use the `WritesJsonOutput` trait.

## Frontend rules

- Use Node 24.
- Read [DESIGN_SYSTEM.md](DESIGN_SYSTEM.md) before you change a page.
- `npm run build` does not check types. Run `npm run types` and `npm run lint:check`.
- The error pages in `resources/views/errors/` load no build assets. If you change a color token in `resources/css/app.css`, change it in `errors/layout.blade.php` too.

## Writing style

Write the docs, the comments of more than one line, the commit messages, the log lines and the user-facing strings in Simplified Technical English (ASD-STE100):

- Procedures: max 20 words in a sentence. Descriptions: max 25 words.
- Active voice. Use `can`, `will` and `must`. Do not use "should", "would", "may", "might" or "could".
- No semicolons and no contractions. Put the condition before the command.

## Pull requests

1. Read the [code of conduct](CODE_OF_CONDUCT.md). It applies to issues, pull requests, and reviews.
2. To report a bug or to ask for a feature, open an issue. If the change is large, open an issue first.
3. Make a branch from `main`.
4. Write the failing test first. Then write the code.
5. Run Pint and the tests for the code that you changed.
6. Open a pull request. Tell what changed and why.

## Pull request titles

The title of each pull request must follow [Conventional Commits](https://www.conventionalcommits.org/en/v1.0.0/). Examples:

- `feat: add the first-run page of a project`
- `fix(ingest): refuse an inactive key`
- `docs: explain the move from Rollbar`

Use one of these types: `feat`, `fix`, `docs`, `style`, `refactor`, `perf`, `test`, `build`, `ci`, `chore` or `revert`. The scope in parentheses is optional.

## Security

Do not open a public issue for a security problem. Report it in private through a GitHub security advisory. [SECURITY.md](SECURITY.md) gives the steps.
