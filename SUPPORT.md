# Get help

## Read the documentation

Start with these files:

- [README.md](README.md): install, the SDK snippets, the move from Rollbar or Sentry to a Mothtrap SDK, production, Postgres, upgrade and backup.
- [INSTALL.md](INSTALL.md): the install steps for an AI agent.
- [ARCHITECTURE.md](ARCHITECTURE.md): how the dashboard, the Rust ingest and the database work together.

## Ask a question

Ask questions in the [Q&A category](https://github.com/amedina068/mothtrap/discussions/categories/q-a) of the Mothtrap discussions. Do not open an issue for a question.

Before you ask, search the old discussions. In your question, give these items:

- The version of Mothtrap and the install method.
- The database: SQLite or Postgres.
- The SDK and its version, for example `mothtrap/mothtrap-laravel` 0.3.0 or `@mothtrap/browser` 0.3.0.
- The steps that you did and the full error.
- The output of `docker exec mothtrap mothtrap doctor --json`. Remove the tokens and the keys first.

## Report a bug or ask for a feature

Open an issue in [this repository](https://github.com/amedina068/mothtrap/issues/new/choose). If a Mothtrap SDK sends an event that Mothtrap refuses or shows incorrectly, give the SDK name and its version. For a problem in a Mothtrap SDK itself, open the issue in the repository of that SDK. Mothtrap v0.9.0 and later do not accept the Sentry and Rollbar SDKs.

## Report a security problem

Do not report a security problem in an issue or a discussion. Read [SECURITY.md](SECURITY.md) and report the problem in private.

## Response time

One person maintains Mothtrap, so answers are not immediate. A question with the version, the steps and the full error gets an answer faster.
