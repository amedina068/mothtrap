# Mothtrap

[![CI](https://github.com/amedina068/mothtrap/actions/workflows/ci.yml/badge.svg)](https://github.com/amedina068/mothtrap/actions/workflows/ci.yml)

A self-hosted error tracker. The Mothtrap SDKs send errors to it. Until v1.0.0, the Sentry and Rollbar SDKs also work. You keep your errors on your own server.

```bash
docker run -d --name mothtrap -p 127.0.0.1:8080:8080 -v mothtrap:/data ghcr.io/amedina068/mothtrap
docker logs -f mothtrap
#   ✓ Mothtrap is ready (5s)
#   → Open http://localhost:8080/setup?token=...
```

You need no `.env` file, no keys and no database server. The setup page creates the owner account, the organization and the first project. Then the app shows the Mothtrap URL and the keys of the project, the SDK snippets and a test command.

The app answers only at its own URL. The default URL is `http://localhost:8080`. If you publish another host port, or you open the app at the IP address of the server, set `APP_URL` to that address, for example `-e APP_URL=http://192.168.1.50:8080`. Without it, the app answers `400` for the IP address, and the page and the links use port 8080. For a domain name, see [Run in production](#run-in-production).

| The issues of a project | An issue with its stack trace |
|---|---|
| ![The issue list with the level, the count of events and users, and a 24-hour chart for each issue](.github/screenshots/issues.webp) | ![An issue page with the Laravel queue context and the stack trace with source context](.github/screenshots/issue.webp) |
| **The first-run page** | **The client keys** |
| ![The first-run page with the DSN, the Rollbar token, the endpoints and the SDK snippets](.github/screenshots/first-event.webp) | ![The Sentry DSN and the Rollbar tokens of a project](.github/screenshots/keys.webp) |

The screenshots show the demo data of `mothtrap demo`.

## What Mothtrap is

- **Its own SDKs and protocol.** The Mothtrap SDKs for Laravel, PHP, Vue and the browser send to `POST /api/ingest/v1/batch`. `docs/ingest-v1.md` describes the protocol. See [Supported SDKs](#supported-sdks).
- **Sentry and Rollbar ingest until v1.0.0.** The official Sentry SDKs send to the Sentry routes (`/api/<project id>/envelope/` and `/store/`). The official Rollbar SDKs send to `/api/1/item/`. These routes are deprecated, removed in v1.0.0. Their answers have a `Deprecation` header, and `doctor` lists the projects that still use them (`legacy_protocols`). [Migrate](#move-from-rollbar) before v1.0.0.
- **One Rust binary.** One [Laravel for Rust](https://laravel.com/rust/docs) app is the dashboard, the ingest, the REST API, the MCP servers, the CLI, the queue worker and the scheduler. The dashboard uses Inertia, React and shadcn/ui.
- **The ingest is part of the app.** The app receives the events, writes them to a spool on disk, and answers at once. A worker in the same process groups the events into issues.
- **One container.** The image holds the binary, the frontend build and Caddy. It uses SQLite in the `/data` volume. Postgres 17 is an option, for example when you already operate Postgres.
- **MIT license.**

`docs/schema.md` is the contract of the tables that the ingest writes and the dashboard reads. `docs/event-model.md` is the contract for the event JSON in `events.payload`. [ARCHITECTURE.md](ARCHITECTURE.md) tells how the parts work together.

## Features

- **SDKs.** `mothtrap/mothtrap-laravel`, `mothtrap/mothtrap-php`, `@mothtrap/browser` and `@mothtrap/vue`. Each project has a server key (`mts_`) for the back end and a browser key (`mtp_`) for the front end.
- **Grouping.** Events with the same exception type and the same in-app frames become one issue. Line numbers do not count. An SDK `fingerprint` (also with `{{ default }}`) replaces the default grouping. An app that moves from rollbar-laravel or rollbar-php to a Mothtrap SDK keeps its issues.
- **Issue pages.** The stack trace with source context, the breadcrumbs (Rollbar telemetry), the tags, the user, the request, the release and the environment.
- **Issue states.** Resolve, resolve in the next release, mute and assign. An event for a resolved issue makes a regression.
- **Alerts.** Email, Slack, Discord and webhook alerts for a new issue, a regression or a threshold rule.
- **Releases and environments.** Mothtrap records each release and each environment that the SDKs send.
- **PII scrubbing.** Before Mothtrap stores an event, it removes passwords, tokens, cookies, `Authorization` headers, card numbers, email addresses, password hashes and token-like URL path parts. The rules are the same as the rules of the Mothtrap SDKs. Each project can add its own rules.
- **Rate limits.** Each project and each key can have a limit of events each minute. Each client address that sends with a browser key has a limit too (`MOTHTRAP_BROWSER_RATE_LIMIT`). Over the limit, the ingest answers `429` with `Retry-After`. The SDKs then wait.
- **Retention.** Mothtrap removes old events after the retention period of the project (90 days by default). The issues and their counters stay.
- **Teams.** Organizations, teams, the owner, admin and member roles, and API tokens. There is no public sign-up. New users join by invitation (see "Add users").
- **Agent-first.** Each Mothtrap command accepts `--json`. An MCP server lets Claude Code, Codex or Cursor read an issue and its stack trace, and resolve the issue.

### Planned

These features are not in v0.4.0:

- **v0.5:** JavaScript source maps with upload and debug IDs, deploys (the command `mothtrap:deploy` of mothtrap-laravel), and a list of allowed origins for each browser key.
- **v0.6:** cron monitors (check-ins) and user feedback.
- **Later:** spike protection, a simple search (`is:unresolved release:1.2`), and these integrations:
  - GitHub: links from stack frames to the code, suspect commits, and resolve by commit.
  - Ticket creation in Linear, GitHub Issues and Jira.
  - Alert channels for Microsoft Teams and PagerDuty.
  - Notification settings for each user, and a digest email.
- **After that:** a query language, tracing, logs, uptime checks, and SSO.

## Supported SDKs

| Package | Platform | Key | Source |
|---|---|---|---|
| `mothtrap/mothtrap-laravel` | Laravel 11, 12 and 13 on PHP 8.2 to 8.5 | Server key | [mothtrap-laravel](https://github.com/amedina068/mothtrap-laravel) |
| `mothtrap/mothtrap-php` | PHP 8.2 to 8.5, with no framework | Server key | [mothtrap-php](https://github.com/amedina068/mothtrap-php) |
| `@mothtrap/vue` | Vue 3.3 and later, with Inertia 1, 2 and 3 as an option | Browser key | [mothtrap-js](https://github.com/amedina068/mothtrap-js/tree/main/vue) |
| `@mothtrap/browser` | Browsers with `fetch` and `Promise` | Browser key | [mothtrap-js](https://github.com/amedina068/mothtrap-js/tree/main/browser) |

The SDKs are pre-1.0 (0.2.x). Their options can change before 1.0. Each SDK needs Mothtrap v0.4.0 or later. The README of each SDK lists all the options. The packages are not on Packagist or npm yet. The install commands on this page work after the first publish.

The server key (`mts_`) is a secret. Keep it in the back end. The browser key (`mtp_`) is public: each visitor of your page can read it and copy it. Thus the ingest limits the events of each client address that sends with a browser key (`MOTHTRAP_BROWSER_RATE_LIMIT`, 100 each minute by default).

Until v1.0.0, Mothtrap also accepts the official Sentry SDKs and Rollbar SDKs. The [SDK compat suite](compat/README.md) tests them. To move an app to a Mothtrap SDK, read [Move from Rollbar](#move-from-rollbar) or [Move from Sentry](#move-from-sentry).

## Send your first error

After the setup, the app opens the first-run page of your project. A new project opens the same page. The page shows the same snippets with the real URL and browser key, and a **Copy** button for each one. The page shows a new server key one time. After that, the server snippets show `mts_...`, and a rotate on the **Keys** page gives a new server key. The legacy SDKs are in a section that is closed at first. When the first event arrives, the page shows "First event received" and a link to the issue.

<!-- sdk-snippets:start -->
<!-- resources/data/sdk-snippets.json makes this block. If you change the file, change this block to match. `cargo test --test sdk_snippets` compares them. -->

### Mothtrap SDKs

Use a Mothtrap SDK. A back end sends with the server key (mts_). A browser sends with the browser key (mtp_). The SDKs are pre-1.0 (0.2.x), so their options can change before 1.0.

<details>
<summary><b>Laravel</b> (<code>mothtrap/mothtrap-laravel</code>)</summary>

1. Install the SDK. Laravel finds the service provider and the Mothtrap facade.

   ```bash
   composer require mothtrap/mothtrap-laravel
   ```

2. Add the URL and the server key to .env and to the secrets of the deploy. The Keys page shows the server key one time, when it is new or after a rotate.

   ```dotenv
   MOTHTRAP_URL=https://mothtrap.example.com
   MOTHTRAP_KEY=mts_...
   ```

3. Add the Mothtrap channel to config/logging.php, and add it to the stack channel.

   ```php
   'stack' => [
       'driver' => 'stack',
       'channels' => ['daily', 'mothtrap'],
   ],

   'mothtrap' => [
       'driver' => 'mothtrap',
       'level' => 'warning',
   ],
   ```

4. Send a test exception and a test message.

   ```bash
   php artisan mothtrap:test
   ```

</details>

<details>
<summary><b>PHP</b> (<code>mothtrap/mothtrap-php</code>)</summary>

1. Install the SDK.

   ```bash
   composer require mothtrap/mothtrap-php
   ```

2. Set the URL and the server key in the environment. The Keys page shows the server key one time, when it is new or after a rotate.

   ```dotenv
   MOTHTRAP_URL=https://mothtrap.example.com
   MOTHTRAP_KEY=mts_...
   ```

3. Start the SDK as early as possible, for example in public/index.php.

   ```php
   require __DIR__.'/../vendor/autoload.php';

   Mothtrap\Mothtrap::init([
       'environment' => 'production',
   ]);
   ```

</details>

<details>
<summary><b>Vue with Inertia</b> (<code>@mothtrap/vue</code>)</summary>

The browser key is public. Each visitor of the page can read it. Never put the server key (mts_) in the front end.

1. Install the SDK.

   ```bash
   npm install @mothtrap/browser @mothtrap/vue
   ```

2. Add the URL and the browser key to .env.

   ```dotenv
   VITE_MOTHTRAP_URL=https://mothtrap.example.com
   VITE_MOTHTRAP_BROWSER_KEY=mtp_...
   VITE_MOTHTRAP_RELEASE="${MOTHTRAP_RELEASE}"
   ```

3. In resources/js/app.js (or app.ts), install the plugin in setup of createInertiaApp. The SSR entry needs no change.

   ```javascript
   import { createMothtrap } from '@mothtrap/vue'
   import { instrumentInertia } from '@mothtrap/vue/inertia'
   import { router } from '@inertiajs/vue3'

   // in setup({ el, App, props, plugin }):
   const app = createApp({ render: () => h(App, props) }).use(plugin)
   app.use(createMothtrap({
     url: import.meta.env.VITE_MOTHTRAP_URL,
     key: import.meta.env.VITE_MOTHTRAP_BROWSER_KEY,
     environment: import.meta.env.MODE,
     release: import.meta.env.VITE_MOTHTRAP_RELEASE,
   }))
   instrumentInertia(router, {
     user: (page) => (page.props.auth?.user ? { id: page.props.auth.user.id } : null),
   })
   app.mount(el)
   ```

</details>

<details>
<summary><b>Browser</b> (<code>@mothtrap/browser</code>)</summary>

The browser key is public. Each visitor of the page can read it. Never put the server key (mts_) in the front end.

1. Install the SDK.

   ```bash
   npm install @mothtrap/browser
   ```

2. Start the SDK one time, before the other code of the page.

   ```javascript
   import * as Mothtrap from "@mothtrap/browser";

   Mothtrap.init({
     url: "https://mothtrap.example.com",
     key: "mtp_...",
     environment: "production",
     release: "shop@2.4.0",
   });
   ```

3. With no bundler, use a script tag in place of steps 1 and 2. Pin the version, and put the SHA-384 hash of that file in integrity.

   ```html
   <script
     src="https://unpkg.com/@mothtrap/browser@0.2.0/dist/mothtrap.iife.js"
     integrity="sha384-oSAvvrCVvh23JFibvlqkImLRLHHIM1BxZC7AUkO7N5qK2QLjxSVmyV+YQtsEXtOl"
     crossorigin="anonymous"
   ></script>
   <script>
     Mothtrap.init({
       url: "https://mothtrap.example.com",
       key: "mtp_...",
     });
   </script>
   ```

</details>

### Legacy SDKs

The Sentry and Rollbar SDKs are deprecated. v1.0.0 removes their routes. Use them only for an app that did not move to a Mothtrap SDK yet. The page /docs/migrate links to the migration guides.

#### Sentry SDK

Use the official Sentry SDK. Set the DSN to the Mothtrap DSN. Change nothing else.

<details>
<summary><b>Laravel</b> (<code>sentry/sentry-laravel</code>)</summary>

1. Install the SDK.

   ```bash
   composer require sentry/sentry-laravel
   ```

2. Add the DSN to .env.

   ```dotenv
   SENTRY_LARAVEL_DSN=https://<key>@mothtrap.example.com/<project id>
   ```

3. Report the exceptions in bootstrap/app.php (Laravel 11 and later).

   ```php
   use Sentry\Laravel\Integration;

   ->withExceptions(function (Exceptions $exceptions): void {
       Integration::handles($exceptions);
   })
   ```

4. Send a test event.

   ```bash
   php artisan sentry:test
   ```

</details>

<details>
<summary><b>PHP</b> (<code>sentry/sentry</code>)</summary>

1. Install the SDK.

   ```bash
   composer require sentry/sentry
   ```

2. Start the SDK as early as possible in your app.

   ```php
   \Sentry\init(['dsn' => 'https://<key>@mothtrap.example.com/<project id>']);

   try {
       thisFunctionThrows();
   } catch (\Throwable $exception) {
       \Sentry\captureException($exception);
   }
   ```

</details>

<details>
<summary><b>JavaScript</b> (<code>@sentry/browser</code>)</summary>

1. Install the SDK.

   ```bash
   npm install @sentry/browser
   ```

2. Start the SDK before the other code of your page.

   ```javascript
   import * as Sentry from '@sentry/browser';

   Sentry.init({
       dsn: 'https://<key>@mothtrap.example.com/<project id>',
   });
   ```

</details>

<details>
<summary><b>Vue</b> (<code>@sentry/vue</code>)</summary>

1. Install the SDK.

   ```bash
   npm install @sentry/vue
   ```

2. Start the SDK before you mount the app.

   ```javascript
   import * as Sentry from '@sentry/vue';
   import { createApp } from 'vue';
   import App from './App.vue';

   const app = createApp(App);

   Sentry.init({
       app,
       dsn: 'https://<key>@mothtrap.example.com/<project id>',
   });

   app.mount('#app');
   ```

</details>

<details>
<summary><b>React</b> (<code>@sentry/react</code>)</summary>

1. Install the SDK.

   ```bash
   npm install @sentry/react
   ```

2. Start the SDK before you render the app.

   ```javascript
   import * as Sentry from '@sentry/react';

   Sentry.init({
       dsn: 'https://<key>@mothtrap.example.com/<project id>',
   });
   ```

</details>

<details>
<summary><b>Node.js</b> (<code>@sentry/node</code>)</summary>

1. Install the SDK.

   ```bash
   npm install @sentry/node
   ```

2. Put this code in instrument.js. Load instrument.js before all other modules.

   ```javascript
   // instrument.js
   const Sentry = require('@sentry/node');

   Sentry.init({
       dsn: 'https://<key>@mothtrap.example.com/<project id>',
   });
   ```

</details>

<details>
<summary><b>Python</b> (<code>sentry-sdk</code>)</summary>

1. Install the SDK.

   ```bash
   pip install sentry-sdk
   ```

2. Start the SDK when your app starts. The SDK finds Django and Flask itself.

   ```python
   import sentry_sdk

   sentry_sdk.init(
       dsn="https://<key>@mothtrap.example.com/<project id>",
   )
   ```

</details>

#### Rollbar SDK

Use the official Rollbar SDK. Set the access token and the endpoint to the Mothtrap values. Change nothing else.

<details>
<summary><b>Laravel</b> (<code>rollbar/rollbar-laravel</code>)</summary>

1. Install the SDK.

   ```bash
   composer require rollbar/rollbar-laravel
   ```

2. Add the token and the endpoint to .env. The rollbar channel must be in the channels list of the stack channel. LOG_STACK=single,rollbar does this only when the stack channel in config/logging.php reads LOG_STACK, as in Laravel 11 and later. If your stack channel does not read LOG_STACK, add 'rollbar' to its channels list.

   ```dotenv
   ROLLBAR_TOKEN=<post_server_item token>
   ROLLBAR_ENDPOINT=https://mothtrap.example.com/api/1/
   LOG_STACK=single,rollbar
   ```

3. Add the endpoint, person_fn and code_version to the rollbar channel in config/logging.php. person_fn sends the logged-in user. code_version sends the release. Set APP_VERSION on each deploy, for example to the Git commit.

   ```php
   'rollbar' => [
       'driver' => 'monolog',
       'handler' => \Rollbar\Laravel\MonologHandler::class,
       'access_token' => env('ROLLBAR_TOKEN'),
       'endpoint' => env('ROLLBAR_ENDPOINT'),
       'level' => 'debug',
       'person_fn' => 'Auth::user',
       'code_version' => env('APP_VERSION'),
   ],
   ```

</details>

<details>
<summary><b>PHP</b> (<code>rollbar/rollbar</code>)</summary>

1. Install the SDK.

   ```bash
   composer require rollbar/rollbar
   ```

2. Start the SDK as early as possible in your app.

   ```php
   \Rollbar\Rollbar::init([
       'access_token' => '<post_server_item token>',
       'endpoint' => 'https://mothtrap.example.com/api/1/',
       'environment' => 'production',
   ]);
   ```

</details>

<details>
<summary><b>JavaScript</b> (<code>rollbar</code>)</summary>

A browser shows the token to each visitor. Use a token with the post_client_item scope.

1. Install the SDK.

   ```bash
   npm install rollbar
   ```

2. Start the SDK before the other code of your page.

   ```javascript
   import Rollbar from 'rollbar';

   const rollbar = new Rollbar({
       accessToken: '<post_client_item token>',
       endpoint: 'https://mothtrap.example.com/api/1/item/',
       captureUncaught: true,
       captureUnhandledRejections: true,
   });
   ```

</details>

<details>
<summary><b>Node.js</b> (<code>rollbar</code>)</summary>

1. Install the SDK.

   ```bash
   npm install rollbar
   ```

2. Start the SDK when your app starts.

   ```javascript
   const Rollbar = require('rollbar');

   const rollbar = new Rollbar({
       accessToken: '<post_server_item token>',
       endpoint: 'https://mothtrap.example.com/api/1/item/',
       captureUncaught: true,
       captureUnhandledRejections: true,
   });
   ```

</details>

<details>
<summary><b>Python</b> (<code>rollbar</code>)</summary>

1. Install the SDK.

   ```bash
   pip install rollbar
   ```

2. Start the SDK when your app starts.

   ```python
   import rollbar

   rollbar.init(
       '<post_server_item token>',
       environment='production',
       endpoint='https://mothtrap.example.com/api/1/',
   )
   ```

</details>

### Send a test event

This command sends a batch of the ingest protocol v1 with one error event. It needs only curl. Replace mts_... with the server key of the project.

```bash
curl -sS -X POST 'https://mothtrap.example.com/api/ingest/v1/batch' \
  -H 'Authorization: Bearer mts_...' \
  -H 'Content-Type: application/json' \
  -d '{"sdk":{"name":"curl","version":"1"},"items":[{"type":"event","data":{"level":"error","message":{"formatted":"Mothtrap test event"}}}]}'
```
<!-- sdk-snippets:end -->

## Move from Rollbar

Move each app from rollbar-laravel, rollbar-php or rollbar.js to a Mothtrap SDK before v1.0.0. [docs/migrate/from-rollbar.md](docs/migrate/from-rollbar.md) has the steps. The issues of a rollbar-laravel or rollbar-php app stay the same issues after the move, because of the grouping bridge (`docs/event-model.md`, "Migration bridge"). The same guide tells how to keep a Rollbar SDK until v1.0.0.

## Move from Sentry

Move each app from sentry-laravel, sentry-php, @sentry/browser or @sentry/vue to a Mothtrap SDK before v1.0.0. [docs/migrate/from-sentry.md](docs/migrate/from-sentry.md) has the steps and the option names side by side. The same guide tells how to keep a Sentry SDK until v1.0.0.

## Run in production

Point a DNS A record for your domain, for example `errors.example.com`, to the server. Then run the installer on the server:

```bash
curl -fsSL https://raw.githubusercontent.com/amedina068/mothtrap/main/install.sh | bash
```

The installer asks for one value, the domain. It checks Docker and the ports, starts the container, waits for the health check and shows the setup URL. Add `--dry-run` to see the commands first. Add `--help` to see all the options.

To start the container yourself, set `APP_DOMAIN` and publish ports 80 and 443:

```bash
docker run -d --name mothtrap --restart unless-stopped \
  -p 80:80 -p 443:443 -p 443:443/udp \
  -e APP_DOMAIN=errors.example.com \
  -v mothtrap:/data \
  ghcr.io/amedina068/mothtrap
```

HTTPS is automatic. Caddy gets the certificate on the first request. `APP_DOMAIN` is the only required variable. The app derives the URL and the cookie settings from it. The DSN of each project uses the same host.

- To put the app behind your own proxy, set `CADDY_ENABLED=false` and send the traffic to port 8080. The proxy must send the ingest routes (`/api/<id>/envelope/`, `/api/<id>/store/` and `/api/1/item/`) to the same port.
- If your proxy is not in the container, set `TRUSTED_PROXIES` to its address, for example `TRUSTED_PROXIES=172.17.0.1`. You can give a comma-separated list of IPs or CIDRs. The app always trusts `127.0.0.1`, the address of the bundled Caddy. Without this setting, the login limit and the other IP limits see the proxy, not the client. A proxy on the host reaches a Compose stack from the gateway of the Docker network. `mothtrap doctor` warns when requests come from a private address that is not a trusted proxy.
- Do not set `TRUSTED_PROXIES=*` when clients can reach the app port with no proxy. With `*`, each client can send `X-Forwarded-For: 127.0.0.1`. Then the IP limits do not work, and `/healthz` shows its full JSON to that client. `mothtrap doctor` warns about `*`.
- Set `APP_DOMAIN` or `APP_URL` to the address that people open. The app answers `400` for a request to another host name. The loopback names `localhost` and `127.0.0.1` always work. To add more host names, set `TRUSTED_HOSTS` to a comma-separated list. The links in emails always use `APP_URL`.
- The Slack, Discord and webhook channels send only to public addresses. To send a webhook to a private network (`10.0.0.0/8`, `172.16.0.0/12`, `192.168.0.0/16`, `100.64.0.0/10` or `fc00::/7`), set `MOTHTRAP_ALLOW_PRIVATE_WEBHOOKS=true`. Loopback, link-local and the cloud metadata addresses stay blocked. With this setting, the "Send a test" button of a channel shows the HTTP status of the private address. Thus an admin of an organization can find the open ports of your private network. Set it only when you trust each admin.
- To send the alert emails, set the `MAIL_*` variables. Without them, the emails go to the log. `MAIL_HOST=localhost` or `127.0.0.1` is the container itself, not the server. For a mail server on the host, use the address of the host on the Docker network, for example `MAIL_HOST=host.docker.internal` with `--add-host=host.docker.internal:host-gateway`. For a mail container, put both containers on one Docker network and use its container name. `docker network connect` does not last: each installer run makes a new container. Set `MOTHTRAP_NETWORK=<network>` on each installer run, and the installer attaches the new container to the network. The same applies to a webhook receiver in a container.
- To run the queue worker in a separate container, set `MOTHTRAP_QUEUE_WORKER=false`.

A version tag (`v0.1.0` and later) publishes the image for `linux/amd64` and `linux/arm64`. To build the image from a clone, run `docker build -t ghcr.io/amedina068/mothtrap .`

## Server size

| Events each month | Peak events each second | CPU and memory | Disk (90 days) |
|---|---|---|---|
| Up to 1 million | 100 | 1 vCPU, 1 GB | 15 GB |
| Up to 10 million | 400 | 2 vCPU, 2 GB | 150 GB |
| Up to 30 million | 400 | 4 vCPU, 4 GB | 450 GB |

Each peak is about half of the measured limit, or less for 1 vCPU. One instance writes about 800 events each second on SQLite, and more CPUs do not increase this limit. [INSTALL.md](INSTALL.md#server-size) gives the disk formula, the retention setting and when to use Postgres. [docs/benchmarks.md](docs/benchmarks.md) gives the method and the raw results.

## Add users

Mothtrap has no public sign-up. The setup page creates the owner. After that, `/register` answers 404, and other people join by invitation:

1. As an owner or an admin, open **Members**.
2. Enter the email of the person and select the role: member or admin.
3. Copy the invitation link. Mothtrap shows the link one time and does not send it by email.
4. Send the link to the person. The link works for 7 days.
5. The person opens the link, sets a name and a password, and joins the organization. A person who has an account logs in and joins with one click.

A new invitation for the same email replaces the open one. On the Members page, you can remove an open invitation, change a role or remove a member.

The `invite-user` tool of the instance-admin MCP server makes the same invitation. It first returns a preview. After you approve it, the agent calls the tool again with `confirm: true`. Then the tool returns the link, and it can also send the link through the mailer of the app.

### If an account is stolen

- A password reset with the "Forgot password" link revokes each API token of the user.
- A password change on the Security page does not revoke the API tokens. To revoke them, run `mothtrap token:list --user=<email>`, then run `mothtrap token:revoke <id>` for each token.
- A change of the email address needs the current password. Mothtrap sends a notice to the old address.

## Install with an AI agent

Paste this prompt into Claude Code, Codex or another agent that has a shell on the server:

```text
Read https://raw.githubusercontent.com/amedina068/mothtrap/main/INSTALL.md and install Mothtrap on this server.
```

The agent installs the app, creates the owner and makes an API token. Its last step gives you two lines that connect your agent to the MCP server of the instance. The first line exports the token. The second line reads the token from that variable, so the token is not in the command:

```bash
export MOTHTRAP_TOKEN='<token>'
claude mcp add --transport http mothtrap https://errors.example.com/mcp \
  --header "Authorization: Bearer ${MOTHTRAP_TOKEN}"
```

To show the lines again, run `docker exec mothtrap mothtrap mcp:connect --client=claude`. The client can also be `codex`, `cursor` or `json`.

With the MCP server, your agent can list the issues, read an issue with its latest stack trace, breadcrumbs and tags, and resolve, mute, assign or comment on an issue.

A second MCP server operates the instance itself: status, doctor, users, tokens, projects, the queue and the health of the ingest. It runs over SSH, with no open port:

```bash
claude mcp add mothtrap-admin -- ssh my-server docker exec -i mothtrap mothtrap mcp:start mothtrap-admin
```

## Postgres

The default database is SQLite in the `/data` volume, with WAL mode. The ingest writes in batches, so SQLite is enough for one server. Postgres 17 does not increase the ingest limit. Use it when you already operate Postgres, when you must back up the database while the app runs, or when the database must be on another server. [Server size](INSTALL.md#server-size) gives the measured numbers. Mothtrap does not support MySQL.

The Compose file has a `postgres` profile:

```bash
git clone https://github.com/amedina068/mothtrap.git
cd mothtrap
cat > .env <<EOF
COMPOSE_PROFILES=postgres
DB_CONNECTION=pgsql
DB_DATABASE=rustybar
DB_USERNAME=rustybar
DB_PASSWORD=$(openssl rand -hex 24)
EOF
```

`COMPOSE_PROFILES=postgres` makes Compose also start Postgres. Do not copy `.env.example` to `.env` for Compose. That file is for development. It sets `APP_ENV=local`, `APP_DEBUG=true` and `APP_URL=http://localhost:8000`, so the app shows debug pages, does not check the host, and makes links to the wrong port. Then start the stack:

```bash
docker compose up -d --build
docker compose logs -f web
```

The Compose stack listens on `127.0.0.1:8080` and does not start Caddy. Put a reverse proxy with TLS on the host in front of it. The ingest uses the database connection of the app.

## Upgrade

To upgrade from v0.2.0, read the v0.3.0 section of [CHANGELOG.md](CHANGELOG.md) first. It gives the backup, the upgrade and the rollback steps.

To upgrade from v0.3.0, read the v0.3.1 section of [CHANGELOG.md](CHANGELOG.md) first. The commands have new names, so scripts, cron lines and MCP configs that use an old name must change.

To upgrade from v0.3.1, read the "Changed" list in the v0.3.2 section of [CHANGELOG.md](CHANGELOG.md) first. The Compose container has a new name, MCP tools refuse unknown arguments, and alert rules see the new level `critical`.

To upgrade from v0.3.2, read the v0.3.3 section of [CHANGELOG.md](CHANGELOG.md). The upgrade changes each alert rule with the minimum level `fatal` to `critical`, so the rule fires for Rollbar `critical` events again.

To upgrade from v0.3.3, read the v0.3.4 section of [CHANGELOG.md](CHANGELOG.md). A PHP 8.4 or later app no longer gets a new issue for a new vendor line or a new deploy folder. The existing issues keep their history, and the upgrade needs no data migration.

To upgrade from v0.3.4, read the v0.3.5 section of [CHANGELOG.md](CHANGELOG.md). Upgrade now: v0.3.5 corrects a high severity advisory in the zstd decoder of the ingest (RUSTSEC-2026-0344). After the upgrade, run `doctor` and read the new `trusted_proxies` check. A password reset now revokes the API tokens of the user, and an email change needs the current password.

To upgrade from v0.3.5, read the v0.3.6 section of [CHANGELOG.md](CHANGELOG.md). A restart on SQLite takes a few seconds, not about 13 seconds. The REST API and the MCP servers answer faster on Postgres under ingest load. Their rate limits now count in memory, so a restart sets the counts back to zero.

To upgrade from v0.3.6, read the v0.3.7 section of [CHANGELOG.md](CHANGELOG.md). v0.3.7 corrects security faults in the ingest and the PII scrubber, and faults of the spool that lost accepted events. Before the upgrade, make sure that `MAIL_PORT`, `MOTHTRAP_API_RATE_LIMIT`, `AUTH_PASSWORD_TIMEOUT` and `MOTHTRAP_SPOOL_MAX_MB` have valid values. A value that is not valid now stops the start of the app.

To upgrade from v0.3.7 or from v0.4.0-beta.1, read the v0.4.0 section of [CHANGELOG.md](CHANGELOG.md). Back up the database first, because a downgrade is not tested. The Sentry DSNs and the Rollbar tokens keep working, but they are deprecated. Each existing project gets a server key and a browser key. Rotate the server key on the Keys page to get a key that an app can use. Before a downgrade to v0.3.7, let the spool drain.

Run the installer again. Or pull the image and start a new container with the same volume:

```bash
docker pull ghcr.io/amedina068/mothtrap
docker rm -f mothtrap
docker run -d --name mothtrap ...   # the same command as before
```

To upgrade from v0.4.0 or older, read the upgrade note of v0.5.0 in [CHANGELOG.md](CHANGELOG.md). v0.5.0 renamed the image to `ghcr.io/amedina068/mothtrap` and the command to `mothtrap`. Keep the volume of the old install. Its default name is `rustybar`. The installer finds the old container and the old volume. To do it yourself:

```bash
docker pull ghcr.io/amedina068/mothtrap
docker rm -f rustybar
docker run -d --name mothtrap ... -v rustybar:/data ghcr.io/amedina068/mothtrap
```

The container runs the new migrations when it starts. On a large database, they can take minutes. During that time, the health check shows "waiting" and the container does not become unhealthy. If the app serves before the migrations are complete, the ingest keeps the events in its spool and logs "waiting for the schema". When the migrations are complete, it writes the events to the database.

## Backup

The `/data` volume holds all the data: the SQLite database, the event spool, the generated `APP_KEY` and the TLS certificates.

```bash
docker stop mothtrap
docker run --rm -v mothtrap:/data -v "$PWD":/backup alpine \
  tar czf /backup/mothtrap-$(date +%F).tar.gz -C /data .
docker start mothtrap
```

While the container is stopped, the SDKs cannot send events.

> [!CAUTION]
> Do not lose the `/data` volume. It holds `APP_KEY`. Mothtrap encrypts the sessions and the notification settings with `APP_KEY`. Without it, all sessions and setup links stop working.

With Postgres, also back up the database with `pg_dump`.

## Operate

Each command accepts `--json` for scripts and agents. With `--json`, stdout holds one JSON object.

| Command | What it does |
|---|---|
| `status` | Shows the version, the database, the queue, the scheduler and the health of the ingest. |
| `doctor` | Finds problems and gives the fix for each. `--fix` applies the safe fixes. |
| `install` | Creates the owner. Returns a one-time login link. `--with-token` also makes an API token. |
| `token:create` | Makes an API token. `token:list` and `token:revoke` manage the tokens. |
| `setup-url` | Shows the setup URL again. |
| `user:list` | Lists the users. |
| `user:password` | Makes a one-time link that sets a new password for a user, with no email. `--reset-two-factor` also turns off two-factor authentication. |
| `project:create` | Creates a project and prints its Mothtrap URL, server key and browser key. The server key shows only here, one time. `--legacy-keys` also gives it a Sentry DSN and Rollbar tokens. `project:list` and `project:keys` show the projects and their keys. |
| `events:prune` | Removes the events that are older than the retention of each project. The scheduler runs it. |
| `demo` | Adds a demo organization with 2 projects and about 30 issues, with `example.com` data. |
| `mcp:connect` | Prints the line that connects an AI agent. |

Run a command in the container: `docker exec mothtrap mothtrap doctor`.

The ingest has its own health route, `/healthz`. It answers `503` when the database does not answer. The container serves it on port 8080. On the host, use the port of the container: 8080 by default, or the `MOTHTRAP_HTTP_PORT` of the installer.

```bash
curl http://localhost:8080/healthz
docker exec mothtrap curl -fsS http://127.0.0.1:8080/healthz
```

## API

The REST API is under `/api/v1`. Each request needs an API token in `Authorization: Bearer <token>`. Make a token with `mothtrap token:create`. The Mothtrap SDKs send to the ingest endpoint `/api/ingest/v1/batch` with the server key or the browser key of a project.

Each instance serves these documents with no login:

| URL | Content |
|---|---|
| `/docs/api` | The API reference page. |
| `/docs/api.json` | The OpenAPI document of the REST API. |
| `/docs/ingest-v1.json` | The OpenAPI document of the ingest protocol v1. `docs/ingest-v1.md` is the full protocol. |
| `/docs/postman.json` | A Postman collection with the REST API and the ingest endpoint. |

The same files are in `docs/api/`. To use Postman, import `docs/api/mothtrap.postman_collection.json` and `docs/api/mothtrap.postman_environment.json`. In the environment, set `baseUrl` to the URL of your instance, and set `apiToken`, `serverKey` and `browserKey`. The files hold no key and no token.

## Contributing

You need Rust, Node 24 and the [Laravel CLI](https://laravel.com/rust/docs/installation). SQLite needs no server.

```bash
npm install
cp .env.example .env
laravel key:generate
laravel migrate
laravel setup-url
laravel dev
```

Open the setup URL. Run the tests with `cargo test` and `npm run check`. Read [CONTRIBUTING.md](CONTRIBUTING.md) before you open a pull request, and [DESIGN_SYSTEM.md](DESIGN_SYSTEM.md) before you change a page.

Report a security problem in private, as [SECURITY.md](SECURITY.md) describes. For questions, read [SUPPORT.md](SUPPORT.md). One person maintains this project, so answers are not immediate.

## License

Mothtrap is free software under the [MIT License](LICENSE).
