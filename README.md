<h1>
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset=".github/brand/mothtrap-wordmark-dark.svg">
    <img src=".github/brand/mothtrap-wordmark.svg" alt="Mothtrap" height="48">
  </picture>
</h1>

[![CI](https://github.com/amedina068/mothtrap/actions/workflows/ci.yml/badge.svg)](https://github.com/amedina068/mothtrap/actions/workflows/ci.yml)

Mothtrap is a self-hosted error tracker. Your apps send their errors to your own server, not to a cloud service.

Install the Mothtrap SDK of your app: `mothtrap/mothtrap-laravel`, `mothtrap/mothtrap-php`, `@mothtrap/vue` or `@mothtrap/browser`. Node.js, Python and React have no Mothtrap SDK yet. For them, use the Sentry SDK until v1.0.0 (see [Supported SDKs](#supported-sdks)).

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
| ![The issue list with the level, the count of events and users, and a 24-hour chart for each issue](.github/screenshots/issues.webp) | ![An issue page with the stack trace, the source context and the breadcrumbs of a Laravel queue job](.github/screenshots/issue.webp) |
| **The first-run page** | **The Keys page** |
| ![The first-run page with the install steps of the Mothtrap SDK for Laravel, with the URL of the project](.github/screenshots/first-event.webp) | ![The Keys page with the server key (mts_) and the browser key (mtp_) of a project](.github/screenshots/keys.webp) |

The screenshots show the demo data of `mothtrap demo`.

## What Mothtrap is

- **Its own SDKs and protocol.** The Mothtrap SDKs for Laravel, PHP, Vue and the browser send to `POST /api/ingest/v1/batch`. `docs/ingest-v1.md` describes the protocol. See [Supported SDKs](#supported-sdks).
- **Sentry and Rollbar SDKs until v1.0.0.** The official Sentry and Rollbar SDKs also send to Mothtrap. Their routes are deprecated, and v1.0.0 removes them. See [Sentry and Rollbar SDKs](#sentry-and-rollbar-sdks).
- **One Rust binary.** One [Laravel for Rust](https://laravel.com/rust/docs) app is the dashboard, the ingest, the REST API, the MCP servers, the CLI, the queue worker and the scheduler. The dashboard uses Inertia, React and shadcn/ui.
- **The ingest is part of the app.** The app receives the events, writes them to a spool on disk, and answers at once. A worker in the same process groups the events into issues.
- **One container.** The image holds the binary, the frontend build and Caddy. It uses SQLite in the `/data` volume. Postgres 17 is an option, for example when you already operate Postgres.
- **MIT license.**

`docs/schema.md` is the contract of the tables that the ingest writes and the dashboard reads. `docs/event-model.md` is the contract for the event JSON in `events.payload`. [ARCHITECTURE.md](ARCHITECTURE.md) tells how the parts work together.

## Features

- **SDKs.** `mothtrap/mothtrap-laravel`, `mothtrap/mothtrap-php`, `@mothtrap/browser` and `@mothtrap/vue`. Each project has a server key (`mts_`) for the back end and a browser key (`mtp_`) for the front end.
- **Grouping.** Events with the same exception type and the same in-app frames become one issue. Line numbers do not count. An SDK `fingerprint` (also with `{{ default }}`) replaces the default grouping.
- **Issue pages.** The stack trace with source context, the breadcrumbs, the tags, the user, the request, the release and the environment.
- **Code links.** Link the GitHub repository of a project, and each app frame opens its file and line on GitHub (see "Link a repository").
- **GitHub App.** The instance owner creates a GitHub App from a manifest with one click. An admin installs it and picks the repository of a project from a list (see "Connect GitHub").
- **GitHub tickets.** Create a GitHub issue from an issue, or link the URL of a GitHub issue (see "Create a ticket").
- **Suspect commits.** A new issue of a project with a GitHub repository gets up to 3 commits that can be its cause, with the reason for each one (see "Suspect commits").
- **Resolve by commit.** A commit message or a merged pull request with `Fixes MOTH-123` resolves the issue. The GitHub webhook resolves it in the next release, and the next deploy that holds the commit sets the exact release (see "Resolve issues from commits").
- **Linear tickets.** Connect Linear with one API key, then create a Linear issue from an issue, or link the URL of a Linear issue (see "Connect Linear").
- **Issue states.** Resolve, resolve in the next release, mute and assign. An event for a resolved issue makes a regression.
- **Short issue ids.** Each issue has a short id, for example `MOTH-48213`, with a copy button on the issue page. Search for it in the issue list, or give it to the MCP `get-issue` tool. `MOTHTRAP_ISSUE_PREFIX` changes the prefix.
- **Alerts.** Email, Slack, Discord, Telegram and webhook alerts for a new issue, a regression or a threshold rule.
- **Releases and environments.** Mothtrap records each release and each environment that the SDKs send.
- **Source maps.** A CI job uploads the source maps of a JavaScript build. The stack traces of minified code then show the original files, lines and functions, with a button for the minified frames (see "Upload source maps").
- **Deploys.** A deploy script sends a `deploy` item with the release, the environment and the commit. The release page lists the deploys with a link to each commit, and the commit of the deploy gives the code links and the suspect commits (see "Send a deploy").
- **PII scrubbing.** Before Mothtrap stores an event, it removes passwords, tokens, cookies, `Authorization` headers, card numbers, email addresses, password hashes and token-like URL path parts. The rules are the same as the rules of the Mothtrap SDKs. Each project can add its own rules.
- **Allowed origins.** A browser key can accept events only from the origins of your site (see "Limit a browser key to your site").
- **Rate limits.** Each project and each key can have a limit of events each minute. Each client address that sends with a browser key has a limit too (`MOTHTRAP_BROWSER_RATE_LIMIT`). Over the limit, the ingest answers `429` with `Retry-After`. The SDKs then wait.
- **Retention.** Mothtrap removes old events after the retention period of the project (90 days by default). The issues and their counters stay.
- **Teams.** Organizations, teams, the owner, admin and member roles, and API tokens. There is no public sign-up. New users join by invitation (see "Add users").
- **Agent-first.** Each Mothtrap command accepts `--json`. An MCP server lets Claude Code, Codex or Cursor read an issue and its stack trace, and resolve the issue.

### Planned

These features are not in v0.5.0:

- **v0.7 or later:** cron monitors (check-ins) and user feedback.
- **Later:** spike protection, a simple search (`is:unresolved release:1.2`), and these integrations:
  - Ticket creation in Jira.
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

### Limit a browser key to your site

Another site can copy your browser key into its own pages. To accept events only from your own site, give the browser key a list of allowed origins:

1. Open the **Keys** page of the project.
2. Click **Edit** on the browser key.
3. In **Allowed origins**, write one origin on each line. Then click **Save the key**.

An origin is the scheme, the host and the port of a page, with no path:

```text
https://shop.example.com
https://*.example.com
http://localhost:5173
```

- Use `https`. Only `localhost` and `127.0.0.1` can use `http`.
- `https://*.example.com` matches each subdomain one level deep, for example `https://eu.example.com`. It does not match `https://example.com` or `https://a.b.example.com`.
- A key can have at most 20 origins. A server key cannot have a list.
- With an empty list, the key accepts events from each website. The Keys page warns about it.

With a list, the ingest refuses a request from another origin, or a request with no `Origin` header, with `403 origin_not_allowed`. The SDK then stops sending. A change reaches the ingest within 5 seconds. A program that is not a browser can send any `Origin` header, so the list does not replace the rate limits.

### Platforms with no Mothtrap SDK

Node.js, Python and React have no Mothtrap SDK yet. For these platforms, use the official Sentry SDK or Rollbar SDK until v1.0.0. The [SDK compat suite](compat/README.md) tests these SDKs with Mothtrap:

| Platform | Sentry SDK | Rollbar SDK |
|---|---|---|
| Node.js | `@sentry/node` | `rollbar` |
| Python with Django or Flask | `sentry-sdk` | `rollbar` (pyrollbar) |
| React | `@sentry/react` | `rollbar` (rollbar.js) |

[Sentry and Rollbar SDKs](#sentry-and-rollbar-sdks) tells how to connect them. v1.0.0 removes the Sentry and Rollbar routes.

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

### Send a test event

This command sends a batch of the ingest protocol v1 with one error event. It needs only curl. Replace mts_... with the server key of the project.

```bash
curl -sS -X POST 'https://mothtrap.example.com/api/ingest/v1/batch' \
  -H 'Authorization: Bearer mts_...' \
  -H 'Content-Type: application/json' \
  -d '{"sdk":{"name":"curl","version":"1"},"items":[{"type":"event","data":{"level":"error","message":{"formatted":"Mothtrap test event"}}}]}'
```
<!-- sdk-snippets:end -->

### Send a deploy

A deploy tells Mothtrap that a release went to an environment, and which commit it holds (ingest protocol 1.2). Send one `deploy` item from your deploy script, after the deploy ends. Only the server key can send a deploy.

```bash
curl -sS -X POST 'https://mothtrap.example.com/api/ingest/v1/batch' \
  -H 'Authorization: Bearer mts_...' \
  -H 'Content-Type: application/json' \
  -H 'Mothtrap-Protocol: 1.2' \
  -d '{
    "sent_at": "'"$(date -u +%Y-%m-%dT%H:%M:%SZ)"'",
    "sdk": {"name": "mothtrap.curl", "version": "1"},
    "items": [{
      "type": "deploy",
      "id": "'"$(uuidgen | tr A-Z a-z)"'",
      "data": {
        "release": "'"$(git rev-parse HEAD)"'",
        "environment": "production",
        "commit": {"sha": "'"$(git rev-parse HEAD)"'", "repository": "acme/shop"}
      }
    }]
  }'
```

- `release` and `environment` must be the same values as in the SDK of the app.
- `commit.sha` is 7 to 40 lowercase hex characters. Send the full 40 characters. `commit.repository` is `owner/name`, not a URL.
- The `id` makes the deploy idempotent. A retry with the same `id` adds no second deploy.
- The answer is `202` with `"status": "accepted"` for the item. A browser key gets `item_type_not_allowed`.
- Open **Releases** in the project, then the release, to see its deploys. `GET /api/v1/projects/{project}/releases/{release}/deploys` and the MCP `list-deploys` tool give the same list.

In a Laravel app, the command `mothtrap:deploy` of mothtrap-laravel sends this item.

### Upload source maps

A minified JavaScript build has stack traces like `app-3f9c2a1b.js:1:48`. Upload the source maps of each build, and Mothtrap shows the original file, line, function and source lines. The original path, for example `resources/js/pages/Checkout.vue`, also gives the code links. Mothtrap never downloads a map from the internet.

1. Make the build write the maps, but do not serve them to the browsers. In `vite.config.ts`, set `build.sourcemap` to `'hidden'`.
2. Give the browser SDK the release of the build, for example the commit SHA. The upload must use the same release.
3. Make an API token with the `releases:write` ability for the CI job: `docker exec mothtrap mothtrap token:create --name=ci --abilities=releases:write`.
4. After the build and before the deploy, upload the maps:

```bash
RELEASE="$(git rev-parse HEAD)"
for map in public/build/assets/*.map; do
  curl -sS --fail-with-body -X POST 'https://mothtrap.example.com/api/v1/projects/1/source-maps' \
    -H "Authorization: Bearer $MOTHTRAP_API_TOKEN" \
    -F "release=$RELEASE" \
    -F 'url_prefix=~/build/assets/' \
    -F "files[]=@$map"
done
```

- The name of a map is `url_prefix` and the file name, for example `~/build/assets/app-3f9c2a1b.js.map`. `~/` matches each host, so one upload serves `https://shop.example.com/build/assets/app-3f9c2a1b.js` and the same path on staging. To match one host only, use the full URL as the prefix.
- One request holds at most 20 files and 50 MiB. A second upload of the same name in the same release replaces the map.
- A map with a `debugId` (the Sentry bundler plugins add it) also matches the events of the Sentry JavaScript SDKs that send `debug_meta`.
- Upload the maps before the deploy. The grouping reads the original frames, so the events from before the upload make another issue.
- The release page lists the maps. `GET /api/v1/projects/{project}/releases/{release}/source-maps` lists them too, and `DELETE /api/v1/projects/{project}/source-maps/{id}` removes one. No route serves the content of a map.
- On the issue page, **Show minified frames** shows the frames as the browser sent them. The REST API and the MCP `get-issue` tool give them in `raw_frames`.
- Each project holds at most 1 GiB of maps (`MOTHTRAP_SOURCE_MAP_PROJECT_MB`). `source-maps:prune` removes each day the maps that no event used in the retention period of the project.

A Vite plugin of `@mothtrap/browser` that sets the release and uploads the maps is planned.

### Sentry and Rollbar SDKs

Until v1.0.0, the official Sentry and Rollbar SDKs also send to Mothtrap. A Sentry SDK sends to `/api/<project id>/envelope/` or `/store/`. A Rollbar SDK sends to `/api/1/item/`. These routes are deprecated. Their answers have a `Deprecation` header, and `doctor` lists the projects that still use them (`legacy_protocols`).

1. Open the **Keys** page of the project.
2. Under **Legacy keys**, add a Sentry DSN or Rollbar tokens.
3. Open the first-run page of the project, and click **Show the legacy SDKs**.
4. Follow the steps for your SDK. Set only the DSN, or the token and the endpoint.

To move an app from a Sentry or Rollbar SDK to a Mothtrap SDK, read [Move from Rollbar](#move-from-rollbar) or [Move from Sentry](#move-from-sentry).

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

HTTPS is automatic. Caddy gets the certificate on the first request. `APP_DOMAIN` is the only required variable. The app derives the URL and the cookie settings from it. The Mothtrap URL of each project uses the same host.

- To put the app behind your own proxy, set `CADDY_ENABLED=false` and send the traffic to port 8080. The proxy must send the ingest route `/api/ingest/v1/batch` to the same port. Until v1.0.0, this also applies to the legacy routes `/api/<id>/envelope/`, `/api/<id>/store/` and `/api/1/item/`.
- If your proxy is not in the container, set `TRUSTED_PROXIES` to its address, for example `TRUSTED_PROXIES=172.17.0.1`. You can give a comma-separated list of IPs or CIDRs. The app always trusts `127.0.0.1`, the address of the bundled Caddy. Without this setting, the login limit and the other IP limits see the proxy, not the client. A proxy on the host reaches a Compose stack from the gateway of the Docker network. `mothtrap doctor` warns when requests come from a private address that is not a trusted proxy.
- Do not set `TRUSTED_PROXIES=*` when clients can reach the app port with no proxy. With `*`, each client can send `X-Forwarded-For: 127.0.0.1`. Then the IP limits do not work, and `/healthz` shows its full JSON to that client. `mothtrap doctor` warns about `*`.
- Set `APP_DOMAIN` or `APP_URL` to the address that people open. The app answers `400` for a request to another host name. The loopback names `localhost` and `127.0.0.1` always work. To add more host names, set `TRUSTED_HOSTS` to a comma-separated list. The links in emails always use `APP_URL`.
- The Slack, Discord, Telegram and webhook channels send only to public addresses. The Telegram channel sends only to `api.telegram.org`. To send a webhook to a private network (`10.0.0.0/8`, `172.16.0.0/12`, `192.168.0.0/16`, `100.64.0.0/10` or `fc00::/7`), set `MOTHTRAP_ALLOW_PRIVATE_WEBHOOKS=true`. Loopback, link-local and the cloud metadata addresses stay blocked. With this setting, the "Send a test" button of a channel shows the HTTP status of the private address. Thus an admin of an organization can find the open ports of your private network. Set it only when you trust each admin.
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

## Send alerts to Telegram

A Telegram channel sends each alert to a chat with your own bot. The chat can be a person, a group or a channel.

1. In Telegram, open @BotFather. Send `/newbot`. Copy the bot token, for example `123456789:ABCdef...`.
2. Add the bot to the group or the channel. In a channel, make the bot an admin that can post messages.
3. For a chat with one person, the person opens the bot and presses **Start**.
4. Send a message in the chat. Then open `https://api.telegram.org/bot<token>/getUpdates`.
5. Copy the value of `chat.id`.
6. As an owner or an admin, open **Channels**. Click **Add a channel**. Select **Telegram**.
7. Enter the bot token and the chat ID. A group ID is a negative number, for example `-1001234567890`. A public channel can also use `@channelname`.
8. Click **Send a test**.

The message shows the issue title, the project, the level, the environment, the release, the event count and a link to the issue. Mothtrap sends the text with the HTML parse mode, and shows the event data as plain text.

The bot token is a secret. Mothtrap stores it encrypted, and the page, the logs and the MCP tools never show it. To change the token, edit the channel and enter the new token. An empty field keeps the stored token.

If Telegram refuses a message, the channel shows the cause and the fix, for example "The user blocked the bot". Mothtrap does not try again after this refusal. If Telegram limits the rate (HTTP 429), the alert waits for the time that Telegram gives, then Mothtrap tries again.

## Link a repository

Link the GitHub repository of a project. Then each app frame of a stack trace opens its file and line on GitHub.

1. As an owner or an admin, open the project. Click **Settings**.
2. In **Repository**, enter the owner and the name, for example `acme/shop`.
3. If the app is in a folder of a monorepo, enter the folder in **Source root**, for example `apps/shop`.
4. If the frames show a full server path, add the folder of the app in **Path prefixes**. For example, add `/var/www/html/` for a Docker image, or `/home/forge/shop/releases/*/` for Envoyer. A `*` matches one folder.
5. Click **Save the repository link**. The preview shows the links of the latest event.

The link opens the commit of the release when the release name is a commit SHA, for example the default release of the Mothtrap PHP SDKs. A short SHA after the last `+` or `@` also works, for example `shop@2026.12.16+a1b2c3d`. With no commit, the link opens the default branch, and the frame shows "Branch". Then the line can be different.

The link needs no GitHub token. Your browser opens the repository with your GitHub login, so a private repository works for each person who can read it.

## Connect GitHub

A GitHub App gives Mothtrap access to the GitHub API. Each instance creates its own app, because there is no central Mothtrap server. The app finds the suspect commits of a new issue, resolves issues from the commits of a deploy, creates GitHub issues, expands a short SHA in a release name to the full commit, and keeps a repository link correct after a rename.

Create the app one time, as the instance owner:

1. Open **Integrations**.
2. Select the owner of the repositories: a GitHub organization or your personal account. For an organization, type its GitHub name. You must be an owner of the organization on GitHub.
3. Keep the app name, or type a new one. App names are unique on github.com.
4. For GitHub Enterprise Server, type the host, for example `github.example.com`. Leave it empty for github.com. GitHub Enterprise Server is tested with fakes only.
5. Click **Create the GitHub App**, then **Continue to GitHub**.
6. On GitHub, click **Create GitHub App**. GitHub sends you back to Mothtrap.

Install the app on the repositories, as an owner or an admin of each organization:

1. Open **Integrations**. Click **Connect GitHub**.
2. On GitHub, select the repositories and click **Install**. GitHub sends you back to Mothtrap.
3. Open the settings of a project. In **Repository**, pick the repository in **Repository on GitHub**, then click **Save the repository link**.

The app asks for these permissions: metadata (read), contents (read), issues (write) and pull requests (read). Each call uses a token that lives at most 55 minutes and covers only the repositories and the permissions of that call.

Mothtrap stores the private key, the client secret and the webhook secret encrypted with `APP_KEY`. If you lose `APP_KEY`, the Integrations page asks the owner to create the app again. To rotate the key, put the old key in `APP_PREVIOUS_KEYS`.

GitHub sends webhooks to `APP_URL/api/integrations/github/webhook`. If `APP_URL` is `localhost` or a private address, GitHub cannot reach the instance, and the app gets no webhook. `doctor` checks the app: the `github` check reports `key_unreadable` when Mothtrap cannot read the key, and `clock_skew` when the clock of the server is wrong.

### Suspect commits

When a new issue arrives in a project with a picked repository, the issue page shows the card **Suspect commits** within about one minute. The card lists up to 3 commits with the reason for each one:

- "Changed `app/Services/Payments.php` in release `shop@1.1+a1b2c3d`": the commit changed the file of an app frame between the previous release and the release of the event.
- "Last changed line 44 of `app/Services/Payments.php`": the GitHub blame of the newest app frame with a line.

Mothtrap needs the commit of the release. Use the commit SHA as the release name (the Mothtrap PHP SDKs do this by default), or put a short SHA after the last `+` or `@`, for example `shop@2026.12.18+a1b2c3d`. If the card says that Mothtrap cannot find the commit, or that no app frame maps to a file, read the text of the card. Then correct the release name or the path prefixes of the project settings.

Each member can click **Find suspect commits** to start a new lookup. A project gets at most 100 lookups in one hour. `GET /api/v1/issues/{issue}` and the MCP `get-issue` tool have the same data in `suspect_commits`.

### Resolve issues from commits

Put a fix reference in a commit message, or in the title or the body of a pull request. Mothtrap resolves the issue in two ways:

- **The GitHub webhook.** When the commit arrives on the default branch, the issue changes to "Resolved in the next release". This needs a public `APP_URL`.
- **The deploy scan.** After the deploy of the commit, the issue changes to "Resolved in release R", where R is the release of the deploy. This needs only outbound calls, so it works behind a firewall.

An example commit message:

```text
Refund the order one time

Fixes MOTH-123
```

- The keywords are `fix`, `fixes`, `fixed`, `close`, `closes`, `closed`, `resolve`, `resolves` and `resolved`, in any case. A `:` after the keyword is optional.
- Put one or more short ids after the keyword, with `,` or `and` between them: `Closes: MOTH-12, MOTH-13 and MOTH-14`. The URL of an issue page on your instance also works.
- A short id with no keyword changes nothing. `See MOTH-12` only names the issue.
- Mothtrap reads at most 20 references from one commit or one pull request.

Both ways need a picked repository in the project settings (see "Connect GitHub").

#### The webhook

The GitHub App sends `push` and `pull_request` to Mothtrap. Mothtrap acts on these deliveries only:

- A push to the default branch of the repository link. Mothtrap reads the message of each commit of the push.
- A pull request that is merged into the default branch. Mothtrap reads the title and the body. The merge commit gives the SHA.

Each issue of the project that a commit names changes to "Resolved in the next release". Events of the current release do not reopen the issue. An event of a later release reopens it. A push to another branch, and a pull request that is closed with no merge, change nothing.

If the issue has no release, Mothtrap does not resolve it, because each old event then reopens it. The activity shows "referenced the issue in commit `a1b2c3d`" only.

The project settings show the time of the last webhook. If GitHub cannot reach your instance, the webhook path does not work, and the deploy scan still works.

#### The deploy scan

The deploy scan needs these items:

1. Deploys with a commit: `commit.sha` in the `deploy` item (see "Send a deploy").
2. A previous deploy with a commit in the same environment. The first deploy of an environment resolves nothing.

Each minute, Mothtrap finds the new deploys with a commit. It reads the commits between the previous deploy and the new deploy with the GitHub compare call, at most 1,000 commits. Each issue of the project that a commit names changes to "Resolved in release R", where R is the release of the deploy. The activity of the issue shows the commit, and the card **Fixed by commits** links to it. An event of R or of a later release reopens the issue. An event of an older release does not.

#### What does not change

Mothtrap changes no issue in these cases:

- The issue belongs to another project. A commit resolves only the issues of the projects that link to its repository.
- A user resolved the issue with no release or in a fixed release, or muted the issue. A user choice wins. The webhook also keeps the state of an issue that a user resolved in the next release.
- The deploy names another repository than the repository link.
- The commit of the new deploy is not after the commit of the previous deploy. This is a rollback or a branch change.
- The commit named the issue before. A second deploy of the same commit, for example to production after staging, writes no second activity row. The push and the merged pull request of the same commit also write one row.

An issue that the webhook resolved "in the next release" moves to "Resolved in release R" when the deploy scan finds the same commit. The project settings show the time of the last deploy with a commit and the result of its scan.

The resolve sends no alert, as a resolve by a user sends none.

### Create a ticket

On the issue page, click **Create ticket**, then **GitHub issue**. Mothtrap creates the ticket in the linked repository of the project. The link must use a repository from the GitHub list of the project settings.

The dialog shows the title and the body before the send, and you can change both. The body has the link to the issue, the short id, the error and the app frames. It has no user data, no request headers and no local variables. An error message can hold personal data, so read the text before you send it. The error text is in code spans, so a `@name` or a `#123` in it does not notify a person or link an issue on GitHub.

Each member can create a ticket, at most 10 each minute. The issue page shows each ticket as a link, for example `acme/shop#57`. The REST API and the MCP `get-issue` tool give the tickets in the `tickets` field.

To save the URL of a GitHub issue that exists, click **Link a ticket**. A link needs no GitHub App. **Unlink** removes the link in Mothtrap only. The ticket stays on GitHub.

## Connect Linear

Mothtrap creates Linear issues with one Linear API key for each organization. Linear shows the person who made the key as the author of each ticket. If that person leaves the Linear workspace, the tickets stop. Then an admin pastes a new key.

Connect Linear, as an owner or an admin of the organization:

1. In Linear, open **Settings**, then **Security and access**. Make a personal API key.
2. In Mothtrap, open **Integrations**. Paste the key in **Linear API key**.
3. Click **Connect Linear**. Mothtrap checks the key with Linear. If Linear refuses the key, Mothtrap saves nothing.
4. In **Team of new tickets**, pick the team. Click **Save Linear settings**.

The page shows the workspace name and the last 4 characters of the key. Mothtrap stores the key encrypted with `APP_KEY`. No page, log line or API answer shows the key. To change the key, paste a new key and save. An empty key field keeps the stored key.

To create a ticket, click **Create ticket** on the issue page, then **Linear issue**. The dialog shows the same text as for GitHub. Mothtrap creates the issue in the team, then adds a link back to the Mothtrap issue. The issue page shows the ticket as a link, for example `ENG-42`.

If Linear refuses the key later, an admin sees **Reconnect Linear** in the **Create ticket** menu and on the Integrations page. Members do not see the Linear item until an admin saves a key that Linear accepts.

**Link a ticket** also accepts a Linear URL, for example `https://linear.app/acme/issue/ENG-42`. A link calls no Linear API, so it works with no key.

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

To upgrade from v0.4.0, read the v0.5.0 section of [CHANGELOG.md](CHANGELOG.md) first. v0.5.0 renamed the image to `ghcr.io/amedina068/mothtrap` and the command to `mothtrap`. Keep the volume of the old install. Its default name is `rustybar`. The installer finds the old container and the old volume. To do it yourself:

```bash
docker pull ghcr.io/amedina068/mothtrap
docker rm -f rustybar
docker run -d --name mothtrap ... -v rustybar:/data ghcr.io/amedina068/mothtrap
```

To upgrade from v0.3.7 or older, read [docs/UPGRADING.md](docs/UPGRADING.md) first. It gives the note of each older version, and each note links to its section in CHANGELOG.md.

From v0.5.0, run the installer again for each upgrade. Or pull the image and start a new container with the same volume:

```bash
docker pull ghcr.io/amedina068/mothtrap
docker rm -f mothtrap
docker run -d --name mothtrap ...   # the same command as before
```

The container runs the new migrations when it starts. On a large database, they can take minutes. During that time, the health check shows "waiting" and the container does not become unhealthy. If the app serves before the migrations are complete, the ingest keeps the events in its spool and logs "waiting for the schema". When the migrations are complete, it writes the events to the database.

## Backup

The `/data` volume holds all the data: the SQLite database, the event spool, the uploaded source maps, the generated `APP_KEY` and the TLS certificates.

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
| `source-maps:prune` | Removes the source maps that no event used in the retention of their project, and the files that no map names. `--dry-run` only counts. The scheduler runs it. |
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
