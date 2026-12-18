# Get help

## Read the documentation

Start with these files:

- [README.md](README.md): install, the SDK snippets, the move from Rollbar or Sentry, production, Postgres, upgrade and backup.
- [INSTALL.md](INSTALL.md): the install steps for an AI agent.
- [ARCHITECTURE.md](ARCHITECTURE.md): how the dashboard, the Rust ingest and the database work together.

## Ask a question

Ask questions in the [Q&A category](https://github.com/amedina068/mothtrap/discussions/categories/q-a) of the Mothtrap discussions. Do not open an issue for a question.

Before you ask, search the old discussions. In your question, give these items:

- The version of Mothtrap and the install method.
- The database: SQLite or Postgres.
- The SDK and its version, for example `sentry/sentry-laravel` 4.10 or `rollbar.js` 2.26.
- The steps that you did and the full error.
- The output of `docker exec mothtrap mothtrap doctor --json`. Remove the tokens and the DSNs first.

## Report a bug or ask for a feature

Open an issue in [this repository](https://github.com/amedina068/mothtrap/issues/new/choose). If an official SDK sends an event that Mothtrap refuses or shows incorrectly, give the SDK name and its version. If the official SDK is a Sentry or Rollbar SDK, the fix goes into Mothtrap. For a problem in a Mothtrap SDK, open the issue in the repository of that SDK.

## Report a security problem

Do not report a security problem in an issue or a discussion. Read [SECURITY.md](SECURITY.md) and report the problem in private.

## Response time

One person maintains Mothtrap, so answers are not immediate. A question with the version, the steps and the full error gets an answer faster.
