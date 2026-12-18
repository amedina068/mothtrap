# Security policy

## Supported versions

Only the latest release gets security fixes. If you run an older version, update to the latest release first.

## Report a security problem

Do not open a public issue, a discussion or a pull request for a security problem. A public report shows the problem to attackers before a fix exists.

Report the problem in private through a GitHub security advisory:

1. Open the **Security** tab of this repository.
2. Click **Report a vulnerability**.
3. Fill in the form and submit it.

Only the maintainer can read the report. Put these items in the report:

- The version or the commit that you tested.
- The install method: the Docker image, Docker Compose from source, or a local install.
- The database: SQLite or Postgres.
- The steps that show the problem.
- The effect: what an attacker can read, change or send.
- A fix or a mitigation, if you have one.

Do not put real events, real stack traces, real DSNs or real API tokens in the report. Use `example.com` and fake values.

## What happens next

One person maintains this project, so answers are not immediate. The maintainer reads each report and replies in the advisory. If the report is correct, the maintainer prepares a fix in the private advisory and publishes a release. Then the advisory becomes public. The advisory gives you credit, unless you ask to stay anonymous.

## Scope

These problems are in scope:

- Authentication and authorization: a user who reads or changes the issues, the events, the keys or the settings of an organization that is not theirs.
- The setup page and the sign-up: an account that a stranger can create without the setup token or an invitation.
- The ingest: an event that Mothtrap accepts for a project without a valid key, an inactive key that Mothtrap accepts, or a Rollbar token that opens the Sentry routes.
- PII scrubbing: a password, a token, a cookie, an `Authorization` header or a card number that Mothtrap stores after the default rules.
- Script injection through event data: a message, a stack frame, a tag, a breadcrumb or a user field that runs script in the dashboard.
- Server-side request forgery through webhook alerts, Slack, Discord or Telegram channels.
- Leaks of a Telegram bot token, a Slack or Discord webhook URL, or a webhook signing secret.
- Leaks of API tokens, MCP tokens, setup tokens, login links or `APP_KEY`.
- A body or an envelope that makes the ingest use memory or disk far above the documented limits.

These problems are not in scope:

- Problems in an instance that you do not own. Test on your own instance only.
- Denial of service from a large volume of valid requests. The rate limits of each project control this case.
- The Mothtrap browser key (`mtp_`), the DSN or the Rollbar client token in a browser app. The protocols make these values public by design. The ingest limits the events of each client address that sends with a browser key (`MOTHTRAP_BROWSER_RATE_LIMIT`).
- Problems that need physical access or a compromised server.
- Problems in the Sentry or Rollbar SDKs themselves. Report them to their maintainers.
- Missing security headers without a demonstrated effect.
