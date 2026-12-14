# Contributing to rustybar

This guide tells you how to run rustybar on your computer, how to test a change, and which rules the code follows.

## Stack

- Rust 1.99 or later and [Laravel for Rust](https://laravel.com/rust/docs) (crate `laravel-rust` 0.3.0, on Axum and Tokio) for the dashboard. The app is at the repo root: `Cargo.toml`, `src/`, `database/` and `tests/`.
- Inertia 3, React 19, TypeScript, shadcn/ui, Tailwind CSS 4 and Vite 8 for the frontend in `resources/js`.
- Rust for the ingest (`ingest/`): an axum HTTP server, a spool on disk and a worker that writes to the database. It is a separate Cargo workspace.
- `cargo test` for the Rust tests. Vitest for the frontend unit tests.
- SQLite by default, and Postgres 17 as an option. MySQL is not supported.

The tag `php-final` marks the last commit of the Laravel PHP app. The port moves one part of the app at a time. The dashboard has the setup page, the login, the logout and the project list now.

[ARCHITECTURE.md](ARCHITECTURE.md) describes the parts. `docs/schema.md` is the database contract between the app and the Rust ingest.

## Local setup

1. Install Rust with rustup, and Node 24. The `.nvmrc` file names the Node version.
2. Install the [Laravel CLI](https://laravel.com/rust/docs/installation): `curl -fsSL https://laravel.com/install.sh | sh`. Without the CLI, use `cargo run --` in place of `laravel`.
3. Install the dependencies, create `.env` and generate the key:

   ```bash
   npm install
   cp .env.example .env
   laravel key:generate
   ```

4. Run the migrations. With SQLite, the app creates `database/database.sqlite`:

   ```bash
   laravel migrate
   ```

5. Get the setup URL:

   ```bash
   laravel rustybar:setup-url
   ```

6. Start the app server, the queue worker and Vite. Then open the setup URL and create the owner account:

   ```bash
   laravel dev
   ```

`laravel dev` runs `npm run dev`. It restarts the server and the worker when a file in `src/`, a migration, `Cargo.toml` or `.env` changes. The app is on `http://localhost:8000`.

To run the release build:

```bash
npm run build
cargo run --release
```

`laravel dev` does not start the Rust ingest. The next section starts it.

## First day: send an event

The `rustybar:install` command and the `dev:ingest` script are not ported yet. Use the setup page to create the owner and the first project. Then start the ingest in a second terminal:

```bash
cargo run --manifest-path ingest/Cargo.toml -p rustybar-ingest
```

Send one Sentry event in a third terminal. Put the key of the DSN in place of `<key>`. The keys page is not ported yet, so read the key from the `project_keys` table (`kind` is `sentry`). The `1` in the URL is the project id.

```bash
curl http://127.0.0.1:8081/api/1/envelope/ \
  -H 'X-Sentry-Auth: Sentry sentry_version=7, sentry_key=<key>' \
  -H 'Content-Type: application/x-sentry-envelope' \
  --data-binary $'{"event_id":"9ec79c33ec9942ab8353589fcb2e04dc"}\n{"type":"event"}\n{"message":"Hello from the first day","level":"error","platform":"php"}\n'
```

The app and the ingest use different ports:

- The app is on `http://localhost:8000`. `SERVER_PORT` changes the port.
- The ingest listens on `127.0.0.1:8081`. `RUSTYBAR_INGEST_ADDR` changes the address.

The ingest reads `.env` and uses the database of the app:

- With SQLite (the default), it opens `DB_DATABASE` (`database/database.sqlite` in `.env.example`).
- With Postgres, it reads the `DB_*` values of `.env`. The app reads the same values.
- It writes its spool to `RUSTYBAR_SPOOL_DIR` (`storage/app/spool` in `.env.example`). A relative path starts at the project folder.

`ingest/rust-toolchain.toml` names the Rust version of the ingest.

### Run the ingest in Docker

If you do not want to build the ingest on your computer, start the ingest in Docker in a second terminal:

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

The command compiles as root, gives `ingest/target` back to your user, and then runs the ingest as your user. Thus your user stays the owner of the SQLite files and the spool. Stop the ingest with Ctrl+C.

This command is for the SQLite default on Linux. Docker Desktop on macOS shares the files through a VM, and SQLite in WAL mode does not work across a VM. On macOS, run the ingest with Cargo.

## Tests

Run the tests of the app. They use an in-memory SQLite database, so they need no server:

```bash
cargo test
```

Run one file or one test:

```bash
cargo test --test setup
cargo test the_page_closes_after_the_setup
```

Run the same tests on Postgres 17. Start Postgres in Docker on a free port, then give the URL to the tests. Each test borrows a copy of the database (`rustybar_test_1` and more), so the user must be able to create databases:

```bash
docker run -d --name rustybar-test-pg -p 55432:5432 \
  -e POSTGRES_DB=rustybar_test -e POSTGRES_PASSWORD=postgres postgres:17-alpine
TEST_DATABASE_URL=postgres://postgres:postgres@127.0.0.1:55432/rustybar_test cargo test
docker rm -f rustybar-test-pg
```

`src/testing.rs` sets the test environment. Write HTTP feature tests in `tests/`, one file for each resource. The `testing-laravel-rust-apps` skill in `.agents/skills/` gives the rules.

The ingest has its own tests. Run the Rust checks of the ingest in Docker. You do not need Rust on your computer. These commands run the same checks as CI, the Postgres tests included:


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

Run the Rust checks of the app before you push:

```bash
cargo fmt
cargo clippy --all-targets
cargo test
```

`rustfmt.toml` sets a line width of 120. Clippy must give no warning.

### Frontend checks

Run the frontend checks before you push. `npm run check` runs the types (`npm run types`), the lint (`npm run lint:check`), the format (`npm run format:check`), the color contrast (`npm run check:contrast`) and the Vitest unit tests (`npm run test`). CI runs the same command.

```bash
npm run check
```

The Wayfinder helpers in `resources/js/routes`, `resources/js/actions` and `resources/js/wayfinder` are committed files. The generator needs PHP, so `php artisan wayfinder:generate` made them one time from the PHP app (tag `php-final`). For a new route, add a helper by hand in the same shape as its sibling files.

`npm run types` also checks `tests/e2e`, `playwright.config.ts`, `vite.config.ts` and `vitest.config.ts` with the Node types (`tsconfig.node.json`).

Put a unit test next to the code that it tests, as `*.test.ts` or `*.test.tsx`. The tests run in jsdom with Testing Library. Test hooks and logic. Do not write snapshot tests of markup. The tests for the shadcn components are in `resources/js/test/ui/`.

CI checks the gzip size of each file in `public/build` after the build. To do the same check on your machine, run these commands:

```bash
npm run build
npm run check:bundle
```

`scripts/bundle-size.mjs` holds the budgets and the first measured numbers. If a change must go past a budget, change the budget in the same pull request and give the reason.

### E2E smoke

`npm run smoke` runs the Playwright tests in `tests/e2e` with axe. The smoke does not work on this branch yet: `playwright.config.ts` starts `php artisan serve`, and `tests/e2e/seed.php` seeds the database with PHP. A later slice moves the server and the seed to Rust.

## Coding agents

`AGENTS.md` holds the rules for coding agents. `CLAUDE.md` imports it. The skills of Laravel for Rust are in `.agents/skills/`. Each skill tells the agent where the framework docs of the installed version are.

## The database contract

Laravel owns every migration. The Rust ingest never changes the schema.

- Each migration is a Rust file in `database/migrations/`. The file name is the migration name in the `migrations` table. Never rename a migration that ran.
- If a migration changes a table in `docs/schema.md`, change the document in the same pull request.
- If the migration changes a table that Rust reads or writes, set `EXPECTED_MIGRATION` in `ingest/crates/ingest-db/src/schema.rs` to the name of the new migration.
- Do not write SQL for one database engine. The code must work on SQLite and on Postgres. `cargo test` with `TEST_DATABASE_URL` runs the tests on Postgres.
- The app stores whole seconds (time precision 0). On SQLite, a `Timestamp` field writes `2026-12-14T10:00:00+00:00`, but the ingest writes `2026-12-14 10:00:00`. Do not compare a time column as text with a value of the other format.

## The installer

The test of `install.sh` was a PHP test. It is not ported yet. Run `shellcheck install.sh` after you change the installer.

- Keep all the code in functions. The last line calls `main`, so a partial download runs nothing.
- Before you open the pull request, run `bash install.sh --dry-run`.

If you change the install steps or a `rustybar:` command, also change `README.md` and `INSTALL.md`. `INSTALL.md` gives the steps to an AI agent, so each command and each JSON field in it must be correct.

## The SDK snippets

`resources/data/sdk-snippets.json` holds the setup snippets of the official Sentry and Rollbar SDKs. The first-run page of a project and `README.md` show the same text. The script that wrote the README block was a PHP script. It is not ported yet, so change the README block by hand.

## Rules for Rust code

- Keep the handlers small. A handler validates the input, calls an action or a query, and answers.
- Put a write operation in `src/actions/`, shared logic in `src/services/`, and a read query that does not fit one model in `src/queries/`.
- Give each resource one handler module in `src/http/handlers/`. Use the CRUD names: `index`, `show`, `create`, `store`, `edit`, `update` and `destroy`.
- Read input with `Valid<T>` or `ValidRequest<T>` and a `#[laravel::input]` struct. Do not use the Axum `Form` or `Query` extractors.
- Send a list of fields to a page, not a model, so a new column never reaches a page.
- A page of one organization must answer 404 to a user of another organization.
- Read the framework docs of the installed version before you use a framework API. The `writing-laravel-rust-apps` skill tells where they are.

## Frontend rules

- Use Node 24.
- Read [DESIGN_SYSTEM.md](DESIGN_SYSTEM.md) before you change a page.
- `npm run build` does not check types. Run `npm run check`.
- The root view is `resources/views/app.html` (MiniJinja). The framework shows its own error pages. The custom error pages of the PHP app are not ported yet.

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
5. Run `cargo fmt`, `cargo clippy --all-targets` and the tests for the code that you changed.
6. Open a pull request. Tell what changed and why.

## Pull request titles

The title of each pull request must follow [Conventional Commits](https://www.conventionalcommits.org/en/v1.0.0/). Examples:

- `feat: add the first-run page of a project`
- `fix(ingest): refuse an inactive key`
- `docs: explain the move from Rollbar`

Use one of these types: `feat`, `fix`, `docs`, `style`, `refactor`, `perf`, `test`, `build`, `ci`, `chore` or `revert`. The scope in parentheses is optional.

## Security

Do not open a public issue for a security problem. Report it in private through a GitHub security advisory. [SECURITY.md](SECURITY.md) gives the steps.
