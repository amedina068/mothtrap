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

`composer dev` does not start the Rust ingest. The next section starts it.

## First day: send an event

These four commands install the app, create the owner and a project, start the app with the ingest, and send one Sentry event. Run the `curl` command in a second terminal:

```bash
composer setup
php artisan rustybar:install --name=Dev --email=dev@example.com --project=demo
composer dev:ingest
curl http://127.0.0.1:8081/api/1/envelope/ \
  -H 'X-Sentry-Auth: Sentry sentry_version=7, sentry_key=<key>' \
  -H 'Content-Type: application/x-sentry-envelope' \
  --data-binary $'{"event_id":"9ec79c33ec9942ab8353589fcb2e04dc"}\n{"type":"event"}\n{"message":"Hello from the first day","level":"error","platform":"php"}\n'
```

`rustybar:install` prints the DSN of the project and a sign-in link. Put the key of the DSN in place of `<key>`. The `1` in the URL is the project id, the last part of the DSN. Open the sign-in link. The issue "Hello from the first day" is in the list of the project.

`composer dev:ingest` starts the processes of `composer dev` and `cargo run -p rustybar-ingest`. The first start compiles the ingest, and this takes some minutes. If one process stops, all processes stop.

The app and the ingest use different ports:

- The app (`php artisan serve`) is on `http://localhost:8000`.
- The ingest listens on `127.0.0.1:8081`. `RUSTYBAR_INGEST_ADDR` changes the address.

The dashboard shows the DSN with the host of `APP_URL`. Locally, an SDK must send to the ingest, not to the app. Use the DSN `http://<key>@127.0.0.1:8081/<project id>`. For Rollbar, use the endpoint `http://127.0.0.1:8081/api/1/` or the item URL `http://127.0.0.1:8081/api/1/item/`.

The ingest reads `.env` and uses the database of the app:

- With SQLite (the default), it opens `database/database.sqlite`. Set `DB_DATABASE` to use a different file.
- With Postgres, it reads the `DB_*` values of `.env`.
- It writes its spool to `RUSTYBAR_SPOOL_DIR` (`storage/app/spool` in `.env.example`). The app reads the same folder. A relative path starts at the project folder.

`composer dev:ingest` needs `sh` and Rust on your computer. `ingest/rust-toolchain.toml` names the Rust version.

### Run the ingest in Docker

If you do not have Rust, start the app with `composer dev`. Then start the ingest in Docker in a second terminal:

```bash
docker run --rm -it --name rustybar-dev-ingest \
  -v "$PWD":/repo -w /repo \
  -v rustybar-cargo-cache:/usr/local/cargo/registry \
  -p 127.0.0.1:8081:8081 \
  -e HOST_UID="$(id -u)" -e HOST_GID="$(id -g)" \
  -e DB_DATABASE=database/database.sqlite \
  -e RUSTYBAR_SPOOL_DIR=storage/app/spool \
  -e RUSTYBAR_INGEST_ADDR=0.0.0.0:8081 \
  rust:1.99.1-slim-trixie \
  bash -c 'cargo build --locked --manifest-path ingest/Cargo.toml -p rustybar-ingest \
    && chown -R "$HOST_UID:$HOST_GID" ingest/target \
    && exec setpriv --reuid="$HOST_UID" --regid="$HOST_GID" --clear-groups ingest/target/debug/rustybar-ingest'
```

The command mounts the whole repository and the `rustybar-cargo-cache` volume. It compiles as root, gives `ingest/target` back to your user, and then runs the ingest as your user. Thus your user stays the owner of the SQLite files and the spool. Stop the ingest with Ctrl+C.

This command is for the SQLite default on Linux. Docker Desktop on macOS shares the files through a VM, and SQLite in WAL mode does not work across a VM. On macOS, install Rust and use `composer dev:ingest`.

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

Run the Rust checks in Docker. You do not need Rust on your computer. These commands run the same checks as CI, the Postgres tests included:

```bash
docker network create rustybar-ingest-test
docker run -d --name rustybar-ingest-test-pg --network rustybar-ingest-test \
  -e POSTGRES_DB=rustybar_test -e POSTGRES_USER=postgres -e POSTGRES_PASSWORD=postgres \
  postgres:17-alpine
docker run --rm --network rustybar-ingest-test \
  -v "$PWD":/repo -w /repo/ingest \
  -v rustybar-cargo-cache:/usr/local/cargo/registry \
  -e TEST_PG_HOST=rustybar-ingest-test-pg -e TEST_PG_PASSWORD=postgres \
  -e HOST_UID="$(id -u)" -e HOST_GID="$(id -g)" \
  rust:1.99.1-slim-trixie \
  bash -c 'rustup component add rustfmt clippy \
    && cargo fmt --all --check \
    && cargo clippy --all-targets --locked -- -D warnings \
    && cargo test --locked
    status=$?; chown -R "$HOST_UID:$HOST_GID" target; exit $status'
docker rm -f rustybar-ingest-test-pg
docker network rm rustybar-ingest-test
```

- The command mounts the whole repository, because the tests of `ingest-core` read `tests/fixtures`.
- The `rustybar-cargo-cache` volume keeps the downloads between runs.
- Cargo runs as root in the container. The last step gives `ingest/target` back to your user.
- If `TEST_PG_HOST` is not set, the Postgres tests do not run, and the other tests run.

`ingest/rust-toolchain.toml`, the `Dockerfile` and the CI use the same Rust version. If you change it, change all three.

## Compat tests

The compat suite sends errors with the official Sentry and Rollbar SDKs to a rustybar image, and checks what rustybar stored. You need Docker and Python 3.11 or later. If you change the ingest, the event model or a route that an SDK calls, run it:

```bash
compat/run.sh --build
compat/run.sh --list
compat/run.sh php-sentry
```

- `--build` builds the image `rustybar-compat:local` from this repository, then runs all cases.
- A case name runs one case against `rustybar-compat:local`. `--image <name>` tests a different image.
- The results go to `compat/.results/<time>/`.

[compat/README.md](compat/README.md) describes the cases, the checks and the options.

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

CI runs Pint and PHPStan, the PHP tests on SQLite and on Postgres, the frontend checks, build and bundle size, the Rust checks, the ingest on a migrated database, and the Docker build on each pull request. The E2E smoke runs on the pull requests to `main` and `feature/react`.

### Frontend checks

Run the frontend checks before you push. `npm run check` runs the types (`npm run types`), the lint (`npm run lint:check`), the format (`npm run format:check`), the color contrast (`npm run check:contrast`) and the Vitest unit tests (`npm run test`). CI runs the same command.

```bash
php artisan wayfinder:generate --with-form
npm run check
```

`npm run types` also checks `tests/e2e`, `playwright.config.ts`, `vite.config.ts` and `vitest.config.ts` with the Node types (`tsconfig.node.json`).

Put a unit test next to the code that it tests, as `*.test.ts` or `*.test.tsx`. The tests run in jsdom with Testing Library. Test hooks and logic. Do not write snapshot tests of markup. The tests for the shadcn components are in `resources/js/test/ui/`.

CI checks the gzip size of each file in `public/build` after the build. To do the same check on your machine, run these commands:

```bash
npm run build
npm run check:bundle
```

`scripts/bundle-size.mjs` holds the budgets and the first measured numbers. If a change must go past a budget, change the budget in the same pull request and give the reason.

### E2E smoke

`npm run smoke` builds the frontend and runs the Playwright tests in `tests/e2e` with axe. Playwright starts `php artisan serve`. `tests/e2e/seed.php` erases and seeds a database that only the smoke uses. Download the browser one time:

```bash
npx playwright install chromium
npm run smoke
```

The smoke uses SQLite in `tests/e2e/.state` by default. These variables change the defaults:

- `E2E_DB_CONNECTION`: set it to `pgsql` to use Postgres, as CI does.
- `E2E_DB_HOST`, `E2E_DB_PORT`, `E2E_DB_DATABASE`, `E2E_DB_USERNAME`, `E2E_DB_PASSWORD`: the Postgres connection. The defaults are `127.0.0.1`, `5432`, `rustybar_e2e`, `postgres` and `postgres`.
- `E2E_CHROMIUM_PATH`: the path of a system Chromium, in place of the browser that Playwright downloads.
- `E2E_PORT`: the port of `php artisan serve`. The default is `8765`.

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
- `npm run build` does not check types. Run `npm run check`.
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
