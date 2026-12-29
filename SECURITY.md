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

Do not put real events, real stack traces, real keys or real API tokens in the report. Use `example.com` and fake values.

## What happens next

One person maintains this project, so answers are not immediate. The maintainer reads each report and replies in the advisory. If the report is correct, the maintainer prepares a fix in the private advisory and publishes a release. Then the advisory becomes public. The advisory gives you credit, unless you ask to stay anonymous.

## Secrets and integrations

This section describes how Mothtrap keeps the secrets of the integrations. [docs/integrations/github.md](docs/integrations/github.md), [docs/integrations/linear.md](docs/integrations/linear.md), [docs/integrations/shortcut.md](docs/integrations/shortcut.md) and [docs/integrations/jira.md](docs/integrations/jira.md) give the setup.

### Stored secrets

| Secret | Where | Who sets it |
|---|---|---|
| The private key, the client secret and the webhook secret of the GitHub App | `github_apps.credentials` | GitHub, in the manifest flow of the instance owner |
| The Linear API key, the Shortcut API token, and the email and the API token of the Jira connection | `organization_integrations.config` | An owner or an admin of the organization |
| The Telegram bot token, the PagerDuty integration key, the webhook URLs of the chat channels, and the signing secret of a webhook | `notification_channels.config` | An owner or an admin of the organization, or Mothtrap for the signing secret |
| The two-factor secret and the recovery codes of a user | `users.two_factor_secret`, `users.two_factor_recovery_codes` | Mothtrap, when the user turns on two-factor login |

- Each value is encrypted with `APP_KEY`: AES-256-CBC with a random IV and an HMAC-SHA256. A read tries `APP_KEY`, then each key in `APP_PREVIOUS_KEYS`.
- No prop, log line, error text, REST answer or MCP answer holds a secret. The Integrations page shows only the name of the workspace or the site, the name of the person who made the key, and the last 4 characters of the key.
- A form that fails validation does not store a secret in the session as old input.
- If `APP_KEY` is lost, Mothtrap cannot read the secrets. The owner creates the GitHub App again, and an admin pastes the Linear key and the Shortcut token again. For Jira, an admin removes the connection and connects the site again.
- The GitHub installation tokens stay in the memory of the process for at most 55 minutes. Each token covers one task: the repositories and the permissions of that task. They never go into the database, the cache or a log.
- The user token of the install step is used for one call, then discarded.
- `OIDC_CLIENT_SECRET` is only in the environment of the process. Mothtrap discards the tokens of the identity provider after each login, and removes the secret, the code and the tokens from each error text before the log.

### Single sign-on

- The ID token comes from the token endpoint over TLS, so Mothtrap does not check its signature (OpenID Connect Core 3.1.3.7). It checks `iss`, `aud`, `azp`, `exp`, `iat`, `nonce` and `sub`, and the state in constant time. The token request has the PKCE verifier. Each URL of the provider must use `https`, except on loopback.
- The issuer and the subject identify a person, never the email. An identity links to a user with the same email only when the provider and Mothtrap both verified this email. The link ends no session and revokes no API token, so the operator reviews the members and the tokens first.
- A member cannot change the own email, and a person with no organization cannot delete the account. Else a member can take the login of another person, or a removed person can come back as a new member.
- A confirmation needs the claim `auth_time`, except with Google, which does not send it. With Google, a person at an open browser can confirm with no password.
- The client secret goes in the `Authorization` header or in the form, and never in both.
- A user from `OIDC_ALLOWED_DOMAINS` is always a member. Single sign-on never makes an instance owner.
- Mothtrap reads the provider only from `OIDC_ISSUER`, which the operator sets. A private address is allowed, and Mothtrap follows no redirect.

### The GitHub webhook

- Mothtrap checks `X-Hub-Signature-256` (an HMAC-SHA256 of the raw body with the webhook secret) in constant time, before it parses the JSON. A missing or wrong signature gets `401`.
- A body larger than 2 MiB gets `413`. One client address can send at most 600 requests each minute.
- `github_webhook_deliveries` keeps each delivery id for 7 days. GitHub signs no timestamp, so this table is the replay guard. A second delivery with the same id does nothing.
- A commit changes only the issues of a project whose repository link has the installation, the GitHub id of the repository and the default branch of the delivery. A commit in one repository never changes an issue of a project that links to another repository.
- The job `ApplyCommitReferences` holds only the parsed commits: the SHA, the first line of the message, the GitHub login, the pull request number and the issue ids. It holds no webhook body and no secret.
- An installation that no Mothtrap organization claimed gets `202` and no other action.

### Outbound calls

- Each GitHub call goes through an SSRF guard. An app on github.com calls only `github.com` and `api.github.com`, on public addresses.
- For a GitHub Enterprise Server, Mothtrap calls only the host that the instance owner typed. A private address is allowed for that host only. Loopback, link-local, multicast and cloud metadata addresses are always blocked.
- The guard resolves the host one time, and the request connects only to the checked addresses. Mothtrap follows no redirect, and each URL must use `https`.
- The Linear endpoint is fixed: `https://api.linear.app/graphql`. The Shortcut host is fixed: `https://api.app.shortcut.com`. A Jira call goes only to `https://<site>.atlassian.net`. The site name has letters, digits and hyphens only.

### Source maps

- Mothtrap never downloads a source map or a script from the internet. A CI upload with an API token that has the `releases:write` ability is the only source.
- No route serves the content of a map. The REST API lists the name, the size and the debug id only.
- The maps are files in `MOTHTRAP_SOURCE_MAP_DIR`, named by their SHA-256. The name of an upload is never part of a path on disk.
- Only the members of the project can see the source lines that a map gives to a stack trace.

## Scope

These problems are in scope:

- Authentication and authorization: a user who reads or changes the issues, the events, the keys or the settings of an organization that is not theirs.
- The setup page and the sign-up: an account that a stranger can create without the setup token or an invitation.
- The ingest: an event that Mothtrap accepts for a project without a valid key, an inactive key that Mothtrap accepts, or a Sentry key or Rollbar token that opens a route.
- PII scrubbing: a password, a token, a cookie, an `Authorization` header, the path of a webhook or a card number that Mothtrap stores after the default rules.
- Script injection through event data: a message, a stack frame, a tag, a breadcrumb or a user field that runs script in the dashboard.
- Server-side request forgery through webhook alerts, chat or PagerDuty channels, or through the GitHub, Linear, Shortcut and Jira calls.
- Leaks of a Telegram bot token, a PagerDuty integration key, the webhook URL of a chat channel, or a webhook signing secret.
- Leaks of the GitHub App credentials, a GitHub installation token, the Linear API key, the Shortcut API token or the Atlassian API token.
- A GitHub webhook delivery that Mothtrap accepts without a valid signature, or a commit that changes an issue of a project that links to another repository.
- A route that serves the content of an uploaded source map, or a source map that Mothtrap downloads from the internet.
- Leaks of API tokens, MCP tokens, setup tokens, login links or `APP_KEY`.
- A body or a batch that makes the ingest use memory or disk far above the documented limits.

These problems are not in scope:

- Problems in an instance that you do not own. Test on your own instance only.
- Denial of service from a large volume of valid requests. The rate limits of each project control this case.
- The Mothtrap browser key (`mtp_`) in a browser app. The protocol makes this value public by design. The ingest limits the events of each client address that sends with a browser key (`MOTHTRAP_BROWSER_RATE_LIMIT`).
- Problems that need physical access or a compromised server.
- Missing security headers without a demonstrated effect.
