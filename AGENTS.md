# Mothtrap

Mothtrap is a self-hosted error tracker. The Mothtrap SDKs send errors to it. Until v1.0.0, the Sentry and Rollbar SDKs also work. One Laravel for Rust binary is the dashboard, the ingest, the REST API, the MCP servers, the CLI, the queue worker and the scheduler. The ingest (`src/ingest/`) receives the events of the SDKs and writes them to the database.

v0.2.0 and older versions were a Laravel PHP app. The tag `php-final` is the last PHP commit. To see the old behavior, run `git show php-final:<path>`.

## Read these files first

- [CONTRIBUTING.md](CONTRIBUTING.md) has the setup, the checks and the code rules. Obey them. This file does not copy them.
- [ARCHITECTURE.md](ARCHITECTURE.md) describes the parts and how they connect.
- [docs/schema.md](docs/schema.md) is the contract of the tables that the ingest writes and the dashboard reads.
- [compat/README.md](compat/README.md) describes the SDK compat suite.

## Project layout

- `src/app.rs`: the application configuration (`Application::configure()`), the migrations, the auth guard, the routing, the middleware and the error statuses.
- `src/routes/web.rs`, `src/routes/api.rs`: the routes. `src/routes/ingest.rs`: the routes of the SDKs, with no session and no CSRF.
- `src/ingest/`: the ingest. `http/` has the protocol v1 of the Mothtrap SDKs (`batch.rs`) and the deprecated Sentry and Rollbar protocols, `pipeline/` has the spool and the worker, `store/` has the SQL of the worker. `crates/ingest-core` has the normalization and the grouping.
- `src/http/handlers/`: one module for each resource. Handlers stay small.
- `src/http/middleware/`: the middleware, with `HandleInertiaRequests` (the shared props).
- `src/actions/`: write operations, for example `create_project` and `create_instance_owner`.
- `src/services/`: shared logic, for example `instance_setup` and `current_organization`.
- `src/queries/`: read queries that do not fit one model, for example `project_stats`.
- `src/models/`: one file for each table, with its factory.
- `src/config/`: the config sections. `database.rs` reads the `DB_*` variables.
- `src/console/`: the console commands, for example `setup-url`.
- `src/routes/api.rs`, `src/routes/mcp.rs`, `src/mcp/`: the REST API and the two MCP servers.
- `src/view.rs`: MiniJinja functions for the root view `resources/views/app.html`.
- `database/migrations/`: the migrations. The file name is the name in the `migrations` table. Never rename a migration that ran.
- `resources/js/pages/`: the React pages. `resources/js/routes` and `wayfinder` are committed route helpers.
- `tests/`: the feature tests (`#[laravel::test]`), one file for each resource.

## Commands

- Run the app with the queue worker and Vite: `laravel dev`. Without the CLI: `npm run dev`.
- Run an app command: `laravel <command>`, or `cargo run -- <command>`.
- Run the tests: `cargo test`. On Postgres: set `TEST_DATABASE_URL`.
- Lint and format Rust: `cargo clippy --workspace --all-targets -- -D warnings` and `cargo fmt`.
- Check the frontend: `npm run check`. Build it: `npm run build`.

## Conventions

- Read the framework docs of the installed version before you use a Laravel for Rust API. Do not guess an API from Laravel PHP. The `writing-laravel-rust-apps` skill tells where the docs are.
- Keep handlers small and resource-oriented: `index`, `show`, `create`, `store`, `edit`, `update` and `destroy`. Put shared logic in `src/actions/`, `src/services/` or `src/queries/`.
- Keep the URLs, the Inertia component names, the prop shapes, the JSON shapes and the CLI output stable. The SDKs, the API clients and the MCP clients of v0.2.0 depend on them.
- Send a list of fields to a page, not a model. A secret never goes into a prop.
- Write HTTP feature tests with the framework fakes. Do not test the framework.

## Skills

Load the skill under `.agents/skills/` for the area of the change:

- `writing-laravel-rust-apps`: the framework docs, the app structure, handlers and Rust style.
- `database-and-models`: models, queries, relationships, migrations and factories.
- `validation-and-input`: `Valid<T>`, `Query<T>`, authorization hooks and rules.
- `auth-and-authorization`: session auth, auth pages and policies.
- `queues-and-workflows`: jobs, workflows, events, listeners and the schedule.
- `testing-laravel-rust-apps`: feature tests, the test database and fakes.
- `inertia-frontend`: Inertia pages, forms, shared props and Vite.
- `upgrading-laravel-rust`: upgrades of `laravel-rust`.

## Before you finish a change

- If you change the Rust code of the app, run `cargo fmt`, `cargo clippy --workspace --all-targets -- -D warnings` and `cargo test`.
- If you change the ingest or `crates/ingest-core`, run `cargo test --workspace`. The ingest tests are in `tests/ingest/` (one test binary, `cargo test --test ingest`).
- If you change the frontend, run `npm run check` and `npm run build`.
- The app owns every migration. If a migration changes a table that the ingest reads or writes, change `EXPECTED_MIGRATION` in `src/ingest/store/schema.rs`.

## React frontend

The dashboard uses React 19, `@inertiajs/react` v3, TypeScript strict, shadcn/ui on Radix, Tailwind CSS 4 and `lucide-react`. SSR is off.

- Pages are in `resources/js/pages/**/*.tsx`. `resources/js/app.tsx` loads each page lazily.
- Do not change the shadcn components in `resources/js/components/ui/*`. Do not run `npx shadcn add`.
- Do not overwrite `components/ui/sonner.tsx` or `hooks/use-mobile.ts` with the shadcn version.
- Inertia props are the only server state. Do not add React Query, SWR, Zustand or Redux.
- Import the routes from `@/routes`. For a new route, add a helper by hand in the shape of the generated files.
- Do not use `dangerouslySetInnerHTML`. Show event data as text.
- Each page has one `h1` and the landmarks `header`, `nav` and `main`. Each input has a label.
- Use sentence case. Do not use an em dash. A button label is a verb and an object.
