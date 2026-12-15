# Get help

## Read the documentation

Start with these files:

- [README.md](README.md): install, the SDK snippets, the move from Rollbar or Sentry, production, Postgres, upgrade and backup.
- [INSTALL.md](INSTALL.md): the install steps for an AI agent.
- [ARCHITECTURE.md](ARCHITECTURE.md): how the dashboard, the Rust ingest and the database work together.

## Ask a question

Ask questions in the [Q&A category](https://github.com/amedina068/rustybar/discussions/categories/q-a) of the rustybar discussions. Do not open an issue for a question.

Before you ask, search the old discussions. In your question, give these items:

- The version of rustybar and the install method.
- The database: SQLite or Postgres.
- The SDK and its version, for example `sentry/sentry-laravel` 4.10 or `rollbar.js` 2.26.
- The steps that you did and the full error.
- The output of `docker exec rustybar rustybar rustybar:doctor --json`. Remove the tokens and the DSNs first.

## Report a bug or ask for a feature

Open an issue in [this repository](https://github.com/amedina068/rustybar/issues/new/choose). If an official SDK sends an event that rustybar refuses or shows incorrectly, give the SDK name and its version. rustybar has no SDKs of its own, so the fix of a compatibility problem goes into rustybar.

## Report a security problem

Do not report a security problem in an issue or a discussion. Read [SECURITY.md](SECURITY.md) and report the problem in private.

## Response time

One person maintains rustybar, so answers are not immediate. A question with the version, the steps and the full error gets an answer faster.
