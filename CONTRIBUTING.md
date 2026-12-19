# Contributing to Mothtrap

Mothtrap is a self-hosted error tracker. The Mothtrap SDKs send errors to it. Until v1.0.0, the Sentry and Rollbar SDKs also work.

This guide tells you how to run Mothtrap on your computer, how to test a change, and which rules the code follows.

## Stack

- Rust 1.99 or later and [Laravel for Rust](https://laravel.com/rust/docs) (crate `laravel-rust` 0.3.0, on Axum and Tokio) for the app. The app is at the repo root: `Cargo.toml`, `src/`, `database/` and `tests/`.
- Inertia 3, React 19, TypeScript, shadcn/ui, Tailwind CSS 4 and Vite 8 for the frontend in `resources/js`.
- The ingest of the SDK events is part of the app (`src/ingest/`): the routes, a spool on disk, and a worker tick that writes to the database. The crate `crates/ingest-core` has the event model, the normalization, the PII scrubber and the grouping. It is a member of the Cargo workspace of the app.
- `cargo test` for the Rust tests. Vitest for the frontend unit tests.
- SQLite by default, and Postgres 17 as an option. MySQL is not supported.

One binary serves the dashboard, the ingest, the REST API, the MCP servers, the CLI, the queue worker and the scheduler. v0.2.0 and older versions were a Laravel PHP app. The tag `php-final` is the last PHP commit.

[ARCHITECTURE.md](ARCHITECTURE.md) describes the parts. `docs/schema.md` is the database contract of the tables that the ingest writes and the dashboard reads.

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
   laravel setup-url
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

The app serves the ingest routes of the SDKs on the same port as the dashboard.

## First day: send an event

Use the setup page to create the owner and the first project. Or run `laravel install --name="Ada" --email=ada@example.com`. The command prints a one-time login link.

Send one Sentry event. Put the key of the DSN in place of `<key>`. The first-run page and the Keys page of the project show the DSN. The `1` in the URL is the project id.

```bash
curl http://127.0.0.1:8000/api/1/envelope/ \
  -H 'X-Sentry-Auth: Sentry sentry_version=7, sentry_key=<key>' \
  -H 'Content-Type: application/x-sentry-envelope' \
  --data-binary $'{"event_id":"9ec79c33ec9942ab8353589fcb2e04dc"}\n{"type":"event"}\n{"message":"Hello from the first day","level":"error","platform":"php"}\n'
```

The ingest uses the database connection of the app. It writes its spool to `MOTHTRAP_SPOOL_DIR` (`storage/app/spool` by default). A relative path starts at the project folder. The `ingest-worker` tick of the server writes the spooled events to the database every 50 ms. The key cache reloads every 5 seconds, so a new key works after at most 5 seconds.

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

Run the same tests on Postgres 17. Start Postgres in Docker on a free port, then give the URL to the tests. Each test borrows a copy of the database (`mothtrap_test_1` and more), so the user must be able to create databases:

```bash
docker run -d --name mothtrap-test-pg -p 55432:5432 \
  -e POSTGRES_DB=mothtrap_test -e POSTGRES_PASSWORD=postgres postgres:17-alpine
TEST_DATABASE_URL=postgres://postgres:postgres@127.0.0.1:55432/mothtrap_test cargo test
docker rm -f mothtrap-test-pg
```

`src/testing.rs` sets the test environment. Write HTTP feature tests in `tests/`, one file for each resource. The `testing-laravel-rust-apps` skill in `.agents/skills/` gives the rules.

The ingest tests are in `tests/ingest/` (one test binary, `cargo test --test ingest`). They send the requests through the test app, and run the worker with `Ingest::process`. `cargo test --workspace` also runs the tests of `crates/ingest-core`, which read `tests/fixtures`.

## Compat tests

The compat suite sends errors with the official Sentry and Rollbar SDKs to a Mothtrap image, and checks what Mothtrap stored. You need Docker and Python 3.11 or later. If you change the ingest, the event model or a route that an SDK calls, run it:

```bash
compat/run.sh --build
compat/run.sh --list
compat/run.sh php-sentry
```

- `--build` builds the image `mothtrap-compat:local` from this repository, then runs all cases.
- A case name runs one case against `mothtrap-compat:local`. `--image <name>` tests a different image.
- The results go to `compat/.results/<time>/`.

[compat/README.md](compat/README.md) describes the cases, the checks and the options.

CI runs the compat suite each week, on each release tag and release candidate tag, and on a pull request that changes `compat/`. It does not run on each push. The contract suite runs on each push.

## Contract suite

The contract suite tests the ingest protocol v1 (`docs/ingest-v1.md`). Its runner and scenarios are in the repo [`mothtrap-protocol`](https://github.com/amedina068/mothtrap-protocol). `contract.lock` pins the tag. The runner sends hand-made batches to a Mothtrap server through a recording proxy. It checks the status, the error codes, the headers, the item results and the CORS answers. Then it reads the stored events and issues through `/api/v1`.

CI runs the suite against the image of the Docker build (`ci.yml`, job `contract`). To run it on your machine, you need Docker or a dev server, Node, `jq` and `git`.

Against a new container of an image:

```bash
docker build --target app -t mothtrap:local .
scripts/contract-suite.sh --image mothtrap:local
```

Against the `docker compose` stack. The container name is `mothtrap` by default:

```bash
docker compose up -d --build
scripts/contract-suite.sh --container mothtrap --url http://127.0.0.1:8080
```

Against the dev server. The CLI must use the same database as the server:

```bash
scripts/contract-suite.sh --cli "cargo run --quiet --" --url http://localhost:8000
```

- The script clones `mothtrap-protocol` at the tag of `contract.lock` into `.mothtrap-protocol/`. `--protocol-dir <dir>` uses a local checkout instead.
- The script makes the owner (if the instance has none), a project, a second project with disabled keys, and an API token. It never prints a key.
- The script changes the keys in the database only in a container with SQLite: it turns off the keys of the second project, it adds a server key and a browser key with the prefixes of protocol 1.0 (`rbs_` and `rbp_`), and it adds a browser key with the allowed origins `https://allowed.example` and `https://*.allowed.example`. With another server, the runner skips `server_key_disabled`, `server_legacy_key`, `server_allowed_origins` and `browser_origin_not_allowed`.
- The script gives the keys to the runner in the variables `MOTHTRAP_CONTRACT_*`. The runner also reads the old names `RUSTYBAR_CONTRACT_*` until v1.0.0.
- Each option after `--` goes to the runner, for example `-- --scenario server_cors --verbose`.

If a scenario fails, decide which side is wrong: the server, the scenario or the protocol text. Correct the server here, or the scenario in `mothtrap-protocol`. If you cannot correct a server bug in the same pull request, open an issue. Then add the scenario and the issue URL to `known_failures` in `contract.lock`. The runner then shows the scenario as `known`, and the job does not fail. To use a new protocol tag, change `protocol_ref` in `contract.lock`.

## Code style and checks

Run the Rust checks of the app before you push:

```bash
cargo fmt
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

`rustfmt.toml` sets a line width of 120. Clippy must give no warning. `clippy.toml` lists the methods that the code must not call, for example `std::thread::sleep` and `std::env::set_var`.

CI runs the tests with [cargo-nextest](https://nexte.st/) (`cargo nextest run --workspace --profile ci`), with the profiles in `.config/nextest.toml`. Each test runs in a process of its own. A test that fails and then passes on the retry shows as `FLAKY`. CI also checks every target with the minimum Rust version (`rust-version` in `Cargo.toml`), and runs `cargo deny` (`deny.toml`) and `cargo machete`.

### Dependency audit

CI runs `cargo audit --deny warnings` and `npm audit --omit=dev --audit-level=high` on each push, on each pull request, each Monday, and before each image release (`.github/workflows/audit.yml`). A new advisory stops the build. To run the audit on your machine:

```bash
cargo install cargo-audit --version 0.23.0 --locked
cargo audit --deny warnings
npm audit --omit=dev --audit-level=high
```

If an advisory has a fixed version, update the crate or the package. Add an advisory to the `ignore` list of `.cargo/audit.toml` only when no fixed version exists. Write the reason next to it.

### Frontend checks

Run the frontend checks before you push. `npm run check` runs the types (`npm run types`), the lint (`npm run lint:check`), the format (`npm run format:check`), the color contrast (`npm run check:contrast`) and the Vitest unit tests (`npm run test`). CI runs the same command.

```bash
npm run check
```

The route helpers in `resources/js/routes` and `resources/js/wayfinder` are committed files. No tool makes them. For a new route, add a helper by hand in the same shape as its sibling files.

`npm run types` also checks `tests/e2e`, `playwright.config.ts`, `vite.config.ts` and `vitest.config.ts` with the Node types (`tsconfig.node.json`).

Put a unit test next to the code that it tests, as `*.test.ts` or `*.test.tsx`. The tests run in jsdom with Testing Library. Test hooks and logic. Do not write snapshot tests of markup. The tests for the shadcn components are in `resources/js/test/ui/`.

CI checks the gzip size of each file in `public/build` after the build. To do the same check on your machine, run these commands:

```bash
npm run build
npm run check:bundle
```

`scripts/bundle-size.mjs` holds the budgets and the first measured numbers. If a change must go past a budget, change the budget in the same pull request and give the reason.

### E2E smoke

`npm run smoke` runs the Playwright tests in `tests/e2e` with axe. It needs no other service.

```bash
cargo build
npx playwright install chromium   # one time
npm run smoke
```

`npm run smoke` builds the frontend. Then `playwright.config.ts` starts the app binary two times, on SQLite files in `tests/e2e/.state`. Before each start, a hidden command prepares the database: `mothtrap e2e:seed` seeds the demo data and the e2e records, and `mothtrap e2e:first-run fresh` makes an empty database for the first-run journey. The commands refuse to run without `MOTHTRAP_E2E=1` or on a database whose name does not contain `e2e`.

- `E2E_BINARY` is the binary to test. The default is `target/debug/mothtrap`.
- `E2E_PORT` is the port of the main server (default 8765). The first-run server uses the next port.
- `E2E_DB_CONNECTION=pgsql` and the `E2E_DB_*` values run the suite on Postgres.
- `E2E_CHROMIUM_PATH` uses a system Chromium, for example `/usr/bin/chromium`.

## Coding agents

`AGENTS.md` holds the rules for coding agents. `CLAUDE.md` imports it. The skills of Laravel for Rust are in `.agents/skills/`. Each skill tells the agent where the framework docs of the installed version are.

## The database contract

The app owns every migration. The ingest never changes the schema.

- Each migration is a Rust file in `database/migrations/`. The file name is the migration name in the `migrations` table. Never rename a migration that ran.
- If a migration changes a table in `docs/schema.md`, change the document in the same pull request.
- If the migration changes a table that the ingest reads or writes, set `EXPECTED_MIGRATION` in `src/ingest/store/schema.rs` to the name of the new migration.
- Do not write SQL for one database engine. The code must work on SQLite and on Postgres. `cargo test` with `TEST_DATABASE_URL` runs the tests on Postgres.
- Start each write transaction of the app with `support::transaction::write`, not with `db::transaction`. On SQLite, it takes the write lock with the first statement and waits for the ingest, up to the busy timeout. A plain `db::transaction` that reads and then writes fails with "database is locked" when the ingest writes between the read and the write.
- The app stores whole seconds (time precision 0). On SQLite, a `Timestamp` field writes `2026-12-14T10:00:00+00:00`, but the ingest writes `2026-12-14 10:00:00`. Do not compare a time column as text with a value of the other format.

## The installer

`tests/install_script.rs` runs `install.sh` against a fake `docker` command. After you change the installer, run `cargo test --test install_script` and `shellcheck install.sh`.

- Keep all the code in functions. The last line calls `main`, so a partial download runs nothing.
- Before you open the pull request, run `bash install.sh --dry-run`.

If you change the install steps or a Mothtrap command, also change `README.md` and `INSTALL.md`. `INSTALL.md` gives the steps to an AI agent, so each command and each JSON field in it must be correct.

## The SDK snippets

`resources/data/sdk-snippets.json` holds the setup snippets of the Mothtrap SDKs, and of the deprecated Sentry and Rollbar SDKs in the group `legacy`. The first-run page of a project and `README.md` show the same text. If you change the JSON file, change the README block to match. `cargo test --test sdk_snippets` fails when they are not the same.

## The API documents

`docs/api/` holds the API documents. The app serves them with no login:

| File | URL |
|---|---|
| `openapi.yaml` and `openapi.json` | `/docs/api.json` (the REST API) |
| `ingest-v1.openapi.yaml` and `ingest-v1.openapi.json` | `/docs/ingest-v1.json` (the ingest protocol v1) |
| `mothtrap.postman_collection.json` | `/docs/postman.json` |
| `mothtrap.postman_environment.json` | Not served. Import it into Postman. |

Each YAML file is the source. If you change a YAML file, change its JSON copy too. `cargo test --test agent_docs` fails when a JSON copy is not the same document as its YAML file.

`scripts/postman.mjs` makes the Postman collection and the environment from the two JSON files. Each request body of the REST API needs an `example` in the spec. After you change an OpenAPI file, make the Postman files again:

```bash
npm run docs:postman
```

`npm run test` fails when the Postman files are out of date. `node scripts/postman.mjs --check` does the same check. The files hold no key and no token. Never put a real key in them.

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
- The root view is `resources/views/app.html` (MiniJinja). The HTTP error pages are the views in `resources/views/errors/`. They load no build assets.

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
5. Run `cargo fmt`, `cargo clippy --workspace --all-targets -- -D warnings` and the tests for the code that you changed.
6. Open a pull request. Tell what changed and why.

## Pull request titles

The title of each pull request must follow [Conventional Commits](https://www.conventionalcommits.org/en/v1.0.0/). Examples:

- `feat: add the first-run page of a project`
- `fix(ingest): refuse an inactive key`
- `docs: explain the move from Rollbar`

Use one of these types: `feat`, `fix`, `docs`, `style`, `refactor`, `perf`, `test`, `build`, `ci`, `chore` or `revert`. The scope in parentheses is optional.

## Release checklist

Do these steps in the pull request of a release:

1. Move the entries of `## [Unreleased]` in `CHANGELOG.md` to a new section with the version and the date.
2. For v0.4.0, set `DEPRECATED_AT` in `src/ingest/http/deprecation.rs` to the release time, in seconds since the Unix epoch. The `Deprecation` header of the Sentry and Rollbar routes gives this time. The v0.4.0 release set it to 2026-12-17 21:45 UTC (`1797543900`). Do not change it in a later release.
3. Before v1.0.0, give the removal date in `MOTHTRAP_LEGACY_SUNSET` at least 60 days before the release. Then the `Sunset` header announces it.

A pre-release, for example `v0.4.0-beta.1`, has other steps:

1. Keep the entries in `## [Unreleased]`. Add one line at the top of the section with the pre-release and its date, and add a compare link for it.
2. Do not change `DEPRECATED_AT`. Only the release that deprecates sets it.
3. Tag the merge commit with an annotated tag, for example `git tag -a v0.4.0-beta.1 -m "Mothtrap v0.4.0-beta.1"`.
4. Create the GitHub release with `gh release create <tag> --prerelease --latest=false`.

The tag push of a pre-release publishes only two image tags: the version (`0.4.0-beta.1`) and `sha-<commit>`. For a pre-release, `docker/metadata-action` gives only the version for each `type=semver` pattern, and `latest=auto` gives no `latest`. Thus `latest`, `0.4` and `0` stay on the last stable release.

## Security

Do not open a public issue for a security problem. Report it in private through a GitHub security advisory. [SECURITY.md](SECURITY.md) gives the steps.
