<h1>
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset=".github/brand/mothtrap-wordmark-dark.svg">
    <img src=".github/brand/mothtrap-wordmark.svg" alt="Mothtrap" height="48">
  </picture>
</h1>

[![CI](https://github.com/amedina068/mothtrap/actions/workflows/ci.yml/badge.svg)](https://github.com/amedina068/mothtrap/actions/workflows/ci.yml)

Mothtrap is a self-hosted error tracker. Your apps send their errors to your own server, not to a cloud service.

[Website](https://mothtrap.amedina.me) · [SDKs](#supported-sdks) · [Client CLI](https://github.com/amedina068/mothtrap-cli) · [Ingest protocol](https://github.com/amedina068/mothtrap-protocol)

Install the Mothtrap SDK of your app: `mothtrap/mothtrap-laravel`, `mothtrap/mothtrap-php`, `@mothtrap/vue`, `@mothtrap/react`, `@mothtrap/browser`, `@mothtrap/node`, `mothtrap` (Python), `mothtrap` (Rust) or `github.com/amedina068/mothtrap-go` (Go). See [Supported SDKs](#supported-sdks).

```bash
docker run -d --name mothtrap -p 127.0.0.1:8080:8080 -v mothtrap:/data ghcr.io/amedina068/mothtrap
docker logs -f mothtrap
#   ✓ Mothtrap is ready (5s)
#   → Open http://localhost:8080/setup?token=...
```

You need no `.env` file, no keys and no database server. The setup page asks for a name, an email address and a password. Mothtrap makes the organization and the first project. Then the app shows the setup guide: choose your app and do its steps. The last step sends a test error, and the guide shows it. For Laravel, three steps are sufficient: install the SDK, add two lines to `.env`, and send the test error. The steps have the URL and the key of the project.

The app answers only at its own URL. The default URL is `http://localhost:8080`. If you publish another host port, or you open the app at the IP address of the server, set `APP_URL` to that address, for example `-e APP_URL=http://192.168.1.50:8080`. Without it, the app answers `400` for the IP address, and the page and the links use port 8080. For a domain name, see [Run in production](#run-in-production).

| The issues of a project | An issue with its stack trace |
|---|---|
| ![The issue list with the level, the count of events and users, and a 24-hour chart for each issue](.github/screenshots/issues.webp) | ![An issue page with the stack trace, the source context and the breadcrumbs of a Laravel queue job](.github/screenshots/issue.webp) |
| **The first-run page** | **The Keys page** |
| ![The setup guide with the three steps of the Mothtrap SDK for Laravel, with the URL and the new key of the project](.github/screenshots/first-event.webp) | ![The Keys page with the server key (mts_) and the browser key (mtp_) of a project](.github/screenshots/keys.webp) |

The screenshots show the demo data of `mothtrap demo`.

## What Mothtrap is

- **Its own SDKs and protocol.** The Mothtrap SDKs for Laravel, PHP, Vue, React, the browser, Node.js, Python, Rust and Go send to `POST /api/ingest/v1/batch`. `docs/ingest-v1.md` describes the protocol. See [Supported SDKs](#supported-sdks).
- **One Rust binary.** One [Laravel for Rust](https://laravel.com/rust/docs) app is the dashboard, the ingest, the REST API, the MCP servers, the CLI, the queue worker and the scheduler. The dashboard uses Inertia, React and shadcn/ui.
- **The ingest is part of the app.** The app receives the events, writes them to a spool on disk, and answers at once. A worker in the same process groups the events into issues.
- **One container.** The image holds the binary, the frontend build and Caddy. It uses SQLite in the `/data` volume. Postgres 17 is an option, for example when you already operate Postgres.
- **MIT license.**

`docs/schema.md` is the contract of the tables that the ingest writes and the dashboard reads. `docs/event-model.md` is the contract for the event JSON in `events.payload`. [ARCHITECTURE.md](ARCHITECTURE.md) tells how the parts work together.

## Features

- **SDKs.** `mothtrap/mothtrap-laravel`, `mothtrap/mothtrap-php`, `@mothtrap/browser`, `@mothtrap/vue`, `@mothtrap/react`, `@mothtrap/node`, `mothtrap` (Python), `mothtrap` (Rust) and `github.com/amedina068/mothtrap-go` (Go). Each project has a server key (`mts_`) for the back end and a browser key (`mtp_`) for the front end.
- **Grouping.** Events with the same cause become one issue: the same exception type and the same in-app frames. For Rust and Go, the message of an error counts too, because their errors keep no stack. Line numbers, release folders, bundle names and the depth of a recursion do not count. An SDK `fingerprint` (also with `{{ default }}`) replaces the default grouping.
- **Issue pages.** The stack trace with source context, the breadcrumbs, the tags, the user, the request, the release and the environment.
- **Code links.** Link the GitHub repository of a project, and each app frame opens its file and line on GitHub (see [GitHub](docs/integrations/github.md#code-links)).
- **GitHub App.** The instance owner creates a GitHub App from a manifest. The Integrations page shows each step. An admin installs it and picks the repository of a project from a list (see [GitHub](docs/integrations/github.md#set-up)).
- **GitHub tickets.** Create a GitHub issue from an issue, or link the URL of a GitHub issue (see [GitHub](docs/integrations/github.md#tickets)).
- **Suspect commits.** A new issue of a project with a GitHub repository gets up to 3 commits that can be its cause, with the reason for each one (see [GitHub](docs/integrations/github.md#suspect-commits)).
- **Resolve by commit.** A commit message or a merged pull request with `Fixes MOTH-123` resolves the issue. The GitHub webhook resolves it in the next release, and the next deploy that holds the commit sets the exact release (see [GitHub](docs/integrations/github.md#resolve-by-commit)).
- **Linear tickets.** Connect Linear with one API key, then create a Linear issue from an issue, or link the URL of a Linear issue (see [Linear](docs/integrations/linear.md)).
- **Shortcut stories.** Connect Shortcut with one API token, then create a Shortcut story from an issue, or link the URL of a story (see [Shortcut](docs/integrations/shortcut.md)).
- **Jira issues.** Connect a Jira Cloud site with one Atlassian API token, then create a Jira issue from an issue, or link the URL of a Jira issue (see [Jira](docs/integrations/jira.md)).
- **Issue states.** Resolve, resolve in the next release, mute and assign. An event for a resolved issue makes a regression. A muted issue is quiet. It comes back by itself, with an alert, when it becomes much more frequent.
- **Delete and discard.** Delete an issue with its events. "Delete and discard" also stops the storage of its next events: Mothtrap only counts them. The issue list says how many errors are discarded, and one page has a button to stop each discard. The title and the culprit of the error stay on that page until then. A delete with no discard removes them too.
- **Short issue ids.** Each issue has a short id, for example `MOTH-48213`, with a copy button on the issue page. Search for it in the issue list, or give it to the MCP tools. `MOTHTRAP_ISSUE_PREFIX` changes the prefix.
- **Alerts.** Email, Slack, Microsoft Teams, Google Chat, Discord, Telegram, PagerDuty and webhook alerts for a new issue, a regression, an issue that gets worse or a threshold rule. A PagerDuty incident closes when you take care of the issue (see [Alerts](docs/alerts.md)).
- **Releases and environments.** Mothtrap records each release and each environment that the SDKs send.
- **Source maps.** A CI job uploads the source maps of a JavaScript build. With the plugin for Vite, no release and no second command are necessary. The stack traces of minified code then show the original files, lines and functions, with a button for the minified frames (see "Upload source maps").
- **Deploys.** A deploy script sends the release, the environment and the commit, with an API token to the REST API or with the server key as a `deploy` item. The release page lists the deploys with a link to each commit, and the commit of the deploy gives the code links and the suspect commits (see "Send a deploy").
- **PII scrubbing.** Before Mothtrap stores an event, it removes passwords, tokens, cookies, `Authorization` headers, card numbers, webhook paths, password hashes and token-like URL path parts. The cause of the error stays, for example `code: "card_declined"`. Each project can add its own rules, and can hide email addresses.
- **Allowed origins.** A browser key can accept events only from the origins of your site (see "Limit a browser key to your site").
- **Rate limits.** Each project and each key can have a limit of events each minute. Each client address that sends with a browser key has a limit too (`MOTHTRAP_BROWSER_RATE_LIMIT`). Over the limit, the ingest answers `429` with `Retry-After`. The SDKs then wait.
- **Storm protection.** One issue that repeats does not hide the other errors. After 100 events of one issue in one minute, Mothtrap counts the next events but does not store their details, and they do not use the rate limit. Each project can change or turn off this limit. When the server loses events, the issue list says how many, why and what to do. An alert storm sends 10 alerts and then one message with the count of the others and the most severe issues.
- **Retention.** Mothtrap removes old events after the retention period of the project (90 days by default). The issues and their counters stay.
- **Roles.** One organization with the owner, admin and member roles, and API tokens. There is no public sign-up. New users join by invitation (see "Add users").
- **Teams.** Each member sees each project by default. You can restrict a project to some teams (see [Restrict a project to some teams](#restrict-a-project-to-some-teams)).
- **Single sign-on.** Members log in with OpenID Connect, for example with Google Workspace, Microsoft Entra ID, Okta or Keycloak. The instance owner keeps a password for an emergency (see [Single sign-on](docs/sso.md)).
- **Agent-first.** Each Mothtrap command accepts `--json`. An MCP server lets Claude Code, Codex or Cursor read an issue and its stack trace, and resolve the issue. A client CLI for your computer triages the errors, records deploys and installs the agent skills. Install it with one command (see [Client CLI (on your computer)](#client-cli-on-your-computer)).

### Planned

Mothtrap does not have these features:

- Cron monitors (check-ins) and user feedback.
- Ticket creation in GitLab.
- An audit log of the dashboard, and a rule that makes two-factor login necessary for all members.
- Notification settings for each user, and a digest email.
- Tracing, log storage and uptime checks.
- Single sign-on with SAML, and user provisioning with SCIM.

## Supported SDKs

| Package | Platform | Key | Source |
|---|---|---|---|
| [`mothtrap/mothtrap-laravel`](https://packagist.org/packages/mothtrap/mothtrap-laravel) | Laravel 11, 12 and 13 on PHP 8.2 to 8.5 | Server key | [mothtrap-laravel](https://github.com/amedina068/mothtrap-laravel) |
| [`mothtrap/mothtrap-php`](https://packagist.org/packages/mothtrap/mothtrap-php) | PHP 8.2 to 8.5, with no framework | Server key | [mothtrap-php](https://github.com/amedina068/mothtrap-php) |
| [`@mothtrap/vue`](https://www.npmjs.com/package/@mothtrap/vue) | Vue 3.3 and later, with Inertia 1, 2 and 3 as an option | Browser key | [mothtrap-js](https://github.com/amedina068/mothtrap-js/tree/main/vue) |
| [`@mothtrap/react`](https://www.npmjs.com/package/@mothtrap/react) | React 18 and later, with Inertia as an option | Browser key | [mothtrap-js](https://github.com/amedina068/mothtrap-js/tree/main/react) |
| [`@mothtrap/browser`](https://www.npmjs.com/package/@mothtrap/browser) | Browsers with `fetch` and `Promise` | Browser key | [mothtrap-js](https://github.com/amedina068/mothtrap-js/tree/main/browser) |
| [`@mothtrap/node`](https://www.npmjs.com/package/@mothtrap/node) | Node.js 18 and later, with Express, Connect and `node:http` helpers | Server key | [mothtrap-js](https://github.com/amedina068/mothtrap-js/tree/main/node) |
| [`mothtrap`](https://pypi.org/project/mothtrap/) (Python) | Python 3.10 to 3.14, with Django, Flask, FastAPI, Starlette, WSGI and ASGI integrations | Server key | [mothtrap-python](https://github.com/amedina068/mothtrap-python) |
| [`mothtrap`](https://crates.io/crates/mothtrap) (Rust) | Rust 1.88 and later, with axum, tower, `tracing`, `log` and anyhow as options | Server key | [mothtrap-rust](https://github.com/amedina068/mothtrap-rust) |
| [`github.com/amedina068/mothtrap-go`](https://pkg.go.dev/github.com/amedina068/mothtrap-go) (Go) | Go 1.25 and later, with `net/http`, Gin and `log/slog` | Server key | [mothtrap-go](https://github.com/amedina068/mothtrap-go) |

The SDKs are pre-1.0. Their options can change before 1.0. Each SDK needs Mothtrap v0.4.0 or later. The README of each SDK lists all the options. The packages are on Packagist, npm, PyPI and crates.io. The Go module is on GitHub.

If your server has no **Rust** and **Go** in the list of platforms, upgrade it before you install one of these two SDKs. An older server accepts their events, but it can put different errors into one issue.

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
- With an empty list, the key accepts events from each website. The Keys page says "Allowed origins: any."

With a list, the ingest refuses a request from another origin, or a request with no `Origin` header, with `403 origin_not_allowed`. The SDK then stops sending. A change reaches the ingest within 5 seconds. A program that is not a browser can send any `Origin` header, so the list does not replace the rate limits.

### Platforms with no Mothtrap SDK

An app on another platform can send its errors to the ingest protocol v1 directly. `docs/ingest-v1.md` has a `curl` example.

## Send your first error

After the setup, the app opens the setup guide of your project. A new project opens the same page. The page shows the same snippets with the real URL and keys, and a **Copy** button for each one. The server key is in the snippets one time, when it is new. After that, the server snippets show `mts_...`. The code with `mts_...` has the button **Make a new server key** in place of **Copy**. This button puts a new key in the snippets. The other keys do not change. When the first event arrives, the page shows "First event received" and a link to the issue. After that, the menu does not show the guide. The **Keys** page has a link to it.

If you do not choose a platform for the project, the first event sets it. A new key works at once.

The same page has the step "Where do alerts go?". Enter an email address, a Slack, Teams, Google Chat, Discord or other webhook URL, or a PagerDuty integration key, then click **Send a test**. Mothtrap sends an alert when a new error starts, and when a resolved error comes back. If the server sends email at the setup, the owner already gets the alerts by email.

<!-- sdk-snippets:start -->
<!-- resources/data/sdk-snippets.json makes this block. If you change the file, change this block to match. `cargo test --test sdk_snippets` compares them. -->

### Mothtrap SDKs

A back end sends with the server key (mts_). A browser sends with the browser key (mtp_).

<details>
<summary><b>Laravel</b> (<code>mothtrap/mothtrap-laravel</code>)</summary>

1. Install the SDK.

   ```bash
   composer require mothtrap/mothtrap-laravel
   ```

2. Add these two lines to `.env`. On your server, set the same two values, then run `php artisan config:cache`.

   ```dotenv
   MOTHTRAP_URL=https://mothtrap.example.com
   MOTHTRAP_KEY=mts_...
   ```

3. Send a test error.

   ```bash
   php artisan mothtrap:test
   ```

**Optional**

4. Mothtrap now gets the exceptions. To send the log messages too, add this channel to `config/logging.php`, and set `LOG_STACK=single,mothtrap` in `.env`.

   ```php
   'mothtrap' => [
       'driver' => 'mothtrap',
       'level' => 'warning',
   ],
   ```

</details>

<details>
<summary><b>PHP</b> (<code>mothtrap/mothtrap-php</code>)</summary>

1. Install the SDK.

   ```bash
   composer require mothtrap/mothtrap-php
   ```

2. Add these two lines to `.env`. Keep `.env` out of git. On your server, set the same two values.

   ```dotenv
   MOTHTRAP_URL=https://mothtrap.example.com
   MOTHTRAP_KEY=mts_...
   ```

3. Start the SDK as early as possible, for example in `public/index.php`.

   ```php
   require __DIR__.'/../vendor/autoload.php';

   Mothtrap\Mothtrap::init();
   ```

4. PHP does not read `.env`. With PHP-FPM or Apache, set the two values in the configuration of the server. With `php -S`, run this command before you start it.

   ```bash
   export $(grep '^MOTHTRAP_' .env)
   ```

5. Add this line after `init()`, open a page of your app one time, then remove the line. The page shows an error or stays empty. This is correct. If no error arrives, a line with `[mothtrap]` in the error log of PHP tells the cause.

   ```php
   throw new Exception('Mothtrap test');
   ```

</details>

<details>
<summary><b>JavaScript (browser)</b> (<code>@mothtrap/browser</code>)</summary>

1. Install the SDK.

   ```bash
   npm install @mothtrap/browser
   ```

2. Add these lines at the top of the entry file, for example `src/main.js`. The browser key is public, so it can be in the code.

   ```javascript
   import * as Mothtrap from '@mothtrap/browser'

   Mothtrap.init({
     url: 'https://mothtrap.example.com',
     key: 'mtp_...',
   })
   ```

3. Open your app in the browser and paste this line in the console. It sends a test error. The first time, the browser can ask you to type `allow pasting`.

   ```javascript
   setTimeout(() => { throw new Error('Mothtrap test') })
   ```

**Optional**

4. To see which deploy has an error, give the release to the build. With Vite, add `release: import.meta.env.VITE_MOTHTRAP_RELEASE` to the options of step 2, then build with this command.

   ```bash
   VITE_MOTHTRAP_RELEASE="$(git rev-parse --short=7 HEAD)" npm run build
   ```

5. With no bundler, put these tags in the `head` of the page in place of steps 1 and 2. The `integrity` hash is for this exact file.

   ```html
   <script
     src="https://unpkg.com/@mothtrap/browser@0.8.0/dist/mothtrap.iife.js"
     integrity="sha384-zfm5dwXu/uDXVWdWhlgEhjfVU39S7kuoH+ZTX3T44jyFN+tksDg6VC1UPb7y+pCP"
     crossorigin="anonymous"
   ></script>
   <script>
     Mothtrap.init({
       url: 'https://mothtrap.example.com',
       key: 'mtp_...',
     })
   </script>
   ```

</details>

<details>
<summary><b>Vue</b> (<code>@mothtrap/vue</code>)</summary>

1. Install the SDK.

   ```bash
   npm install @mothtrap/browser @mothtrap/vue
   ```

2. In `src/main.js` (or `main.ts`), add the marked lines. Do not replace the file. The browser key is public, so it can be in the code.

   ```javascript
   import { createApp } from 'vue'
   import { createMothtrap } from '@mothtrap/vue' // Add this line.
   import App from './App.vue'
   // Keep your other imports.

   createApp(App)
     // Add the 4 lines of .use().
     .use(createMothtrap({
       url: 'https://mothtrap.example.com',
       key: 'mtp_...',
     }))
     .mount('#app')
   ```

   With Inertia, do this in `resources/js/app.js` (or `app.ts`) in place of the code above. The SSR entry needs no change.

   ```javascript
   import { createInertiaApp, router } from '@inertiajs/vue3'
   // Add the lines from here to instrumentInertia(). Keep your other imports.
   import { createMothtrap, init } from '@mothtrap/vue'
   import { instrumentInertia } from '@mothtrap/vue/inertia'

   init({
     url: 'https://mothtrap.example.com',
     key: 'mtp_...',
   })
   instrumentInertia(router, {
     user: ({ props: { auth } }) => (auth?.user ? { id: auth.user.id } : null),
   })

   createInertiaApp({
     // Keep your other options.
     setup({ el, App, props, plugin }) {
       createApp({ render: () => h(App, props) })
         .use(plugin)
         .use(createMothtrap()) // Add this line.
         .mount(el)
     },
   })
   ```

3. Open your app in the browser and paste this line in the console. It sends a test error. The first time, the browser can ask you to type `allow pasting`.

   ```javascript
   setTimeout(() => { throw new Error('Mothtrap test') })
   ```

**Optional**

4. To see which deploy has an error, give the release to the build. With Vite, add `release: import.meta.env.VITE_MOTHTRAP_RELEASE` to the options of step 2, then build with this command.

   ```bash
   VITE_MOTHTRAP_RELEASE="$(git rev-parse --short=7 HEAD)" npm run build
   ```

</details>

<details>
<summary><b>React</b> (<code>@mothtrap/react</code>)</summary>

1. Install the SDK.

   ```bash
   npm install @mothtrap/browser @mothtrap/react
   ```

2. Add these lines at the top of `src/main.jsx` (or `main.tsx`). The browser key is public, so it can be in the code.

   ```javascript
   import { init } from '@mothtrap/react'

   init({
     url: 'https://mothtrap.example.com',
     key: 'mtp_...',
   })
   ```

3. Open your app in the browser and paste this line in the console. It sends a test error. The first time, the browser can ask you to type `allow pasting`.

   ```javascript
   setTimeout(() => { throw new Error('Mothtrap test') })
   ```

**Optional**

4. To see the component of an error, and to show a text in place of an empty page, change `createRoot` in the same file. On React 18, remove `reactErrorHandler()`.

   ```jsx
   import { ErrorBoundary, reactErrorHandler } from '@mothtrap/react'

   createRoot(document.getElementById('root'), reactErrorHandler()).render(
     <ErrorBoundary fallback={<p>Something went wrong.</p>}>
       <App />
     </ErrorBoundary>,
   )
   ```

5. To see which deploy has an error, give the release to the build. With Vite, add `release: import.meta.env.VITE_MOTHTRAP_RELEASE` to the options of step 2, then build with this command.

   ```bash
   VITE_MOTHTRAP_RELEASE="$(git rev-parse --short=7 HEAD)" npm run build
   ```

</details>

<details>
<summary><b>Node.js</b> (<code>@mothtrap/node</code>)</summary>

1. Install the SDK.

   ```bash
   npm install @mothtrap/node
   ```

2. Add these two lines to `.env`. Keep `.env` out of git. On your server, set the same two values.

   ```dotenv
   MOTHTRAP_URL=https://mothtrap.example.com
   MOTHTRAP_KEY=mts_...
   ```

3. Start the SDK at the top of the entry file, for example `app.js`. If the file uses `require`, add these lines.

   ```javascript
   const Mothtrap = require('@mothtrap/node')

   Mothtrap.init()
   ```

   If the file uses `import`, add these lines in place of the lines above.

   ```javascript
   import * as Mothtrap from '@mothtrap/node'

   Mothtrap.init()
   ```

4. With Express, add `requestHandler()` before the routes and `errorHandler()` after the routes.

   ```javascript
   app.use(Mothtrap.requestHandler())

   // The routes of the app.

   app.use(Mothtrap.errorHandler())
   ```

5. If your app does not load `.env`, start it with this command from now on. The app stays open, so do step 6 in another terminal.

   ```bash
   node --env-file=.env app.js
   ```

6. Send a test error through your app. The command starts `app.js`, then stops with the error `Mothtrap test`. This is correct. A line that starts with `[mothtrap]` tells the cause of a problem.

   ```bash
   node --env-file=.env --import ./app.js -e "throw new Error('Mothtrap test')"
   ```

**Optional**

7. To see which deploy has an error, set the release in the deploy, before the app starts.

   ```bash
   export MOTHTRAP_RELEASE="$(git rev-parse --short=7 HEAD)"
   ```

</details>

<details>
<summary><b>Python</b> (<code>mothtrap</code>)</summary>

1. Install the SDK.

   ```bash
   pip install mothtrap
   ```

2. Add these two lines to `.env`. Keep `.env` out of git. On your server, set the same two values.

   ```dotenv
   MOTHTRAP_URL=https://mothtrap.example.com
   MOTHTRAP_KEY=mts_...
   ```

3. Start the SDK at the top of the entry file, for example `app.py`.

   ```python
   import mothtrap

   mothtrap.init()
   ```

4. With Flask, add the integration after you make the app.

   ```python
   from mothtrap.integrations.flask import init_app

   init_app(app)
   ```

5. Load the two values in the terminal. If your app does not load `.env`, do this each time before you start the app.

   ```bash
   export $(grep '^MOTHTRAP_' .env)
   ```

6. Send a test error through your app. The command imports `app.py`. No output is correct. A line that starts with `[mothtrap]` tells the cause of a problem.

   ```bash
   python -c "import app, mothtrap; mothtrap.capture_exception(Exception('Mothtrap test'))"
   ```

</details>

<details>
<summary><b>Django</b> (<code>mothtrap</code>)</summary>

1. Install the SDK.

   ```bash
   pip install mothtrap
   ```

2. Add these two lines to `.env`. Keep `.env` out of git. On your server, set the same two values.

   ```dotenv
   MOTHTRAP_URL=https://mothtrap.example.com
   MOTHTRAP_KEY=mts_...
   ```

3. Add the app and the middleware to `settings.py`. Put the middleware first.

   ```python
   INSTALLED_APPS = [
       "mothtrap.integrations.django",
       # ...
   ]

   MIDDLEWARE = [
       "mothtrap.integrations.django.MothtrapMiddleware",
       # ...
   ]

   MOTHTRAP = {}
   ```

4. Load the two values in the terminal. If your app does not load `.env`, do this each time before you start the app.

   ```bash
   export $(grep '^MOTHTRAP_' .env)
   ```

5. Send a test error through your app. A line that starts with `[mothtrap]` tells the cause of a problem.

   ```bash
   python manage.py shell -c "import mothtrap; mothtrap.capture_exception(Exception('Mothtrap test'))"
   ```

</details>

<details>
<summary><b>FastAPI</b> (<code>mothtrap</code>)</summary>

1. Install the SDK.

   ```bash
   pip install mothtrap
   ```

2. Add these two lines to `.env`. Keep `.env` out of git. On your server, set the same two values.

   ```dotenv
   MOTHTRAP_URL=https://mothtrap.example.com
   MOTHTRAP_KEY=mts_...
   ```

3. In `main.py`, start the SDK before the app. Add the Mothtrap middleware after your other middleware.

   ```python
   from fastapi import FastAPI
   import mothtrap
   from mothtrap.integrations.asgi import MothtrapASGIMiddleware

   mothtrap.init()
   app = FastAPI()
   # Add your other middleware here.
   app.add_middleware(MothtrapASGIMiddleware)
   ```

4. Load the two values in the terminal. If your app does not load `.env`, do this each time before you start the app.

   ```bash
   export $(grep '^MOTHTRAP_' .env)
   ```

5. Send a test error through your app. The command imports `main.py`. No output is correct. A line that starts with `[mothtrap]` tells the cause of a problem.

   ```bash
   python -c "import main, mothtrap; mothtrap.capture_exception(Exception('Mothtrap test'))"
   ```

</details>

<details>
<summary><b>Rust</b> (<code>mothtrap</code>)</summary>

1. Install the SDK with the features of your app.

   ```bash
   cargo add mothtrap --features axum,tracing
   ```

2. Add these two lines to `.env`. Keep `.env` out of git. On your server, set the same two values.

   ```dotenv
   MOTHTRAP_URL=https://mothtrap.example.com
   MOTHTRAP_KEY=mts_...
   ```

3. Start the SDK at the start of `main`. Keep the value in a variable until `main` ends, because it sends the last errors.

   ```rust
   let _mothtrap = mothtrap::init(mothtrap::Options::new().environment("production"));
   ```

4. With axum, add the layer last. It sends the route and the request with each error.

   ```rust
   let app = app.layer(mothtrap::integrations::axum::layer());
   ```

5. Load the two values in the terminal. If your app does not load `.env`, do this each time before you start the app.

   ```bash
   export $(grep '^MOTHTRAP_' .env)
   ```

6. Send a test message. Add this line after the line of step 3 and start your app with `cargo run`. Then remove the line. A line that starts with `[mothtrap]` tells the cause of a problem.

   ```rust
   mothtrap::capture_message("Mothtrap works", mothtrap::Level::Info);
   ```

**Optional**

7. To send each `tracing::error!`, add the Mothtrap layer to your subscriber.

   ```rust
   use tracing_subscriber::layer::SubscriberExt as _;
   use tracing_subscriber::util::SubscriberInitExt as _;

   tracing_subscriber::registry()
       .with(tracing_subscriber::fmt::layer())
       .with(mothtrap::integrations::tracing::layer())
       .init();
   ```

8. To see the file and the line of each frame of a release build, add this to `Cargo.toml`.

   ```toml
   [profile.release]
   debug = "limited"
   ```

</details>

<details>
<summary><b>Go</b> (<code>github.com/amedina068/mothtrap-go</code>)</summary>

1. Install the SDK.

   ```bash
   go get github.com/amedina068/mothtrap-go
   ```

2. Add these two lines to `.env`. Keep `.env` out of git. On your server, set the same two values.

   ```dotenv
   MOTHTRAP_URL=https://mothtrap.example.com
   MOTHTRAP_KEY=mts_...
   ```

3. Start the SDK at the start of `main`. `Recover` sends a panic of `main`. `Close` sends the last errors before the app ends.

   ```go
   import (
   	"log"

   	mothtrap "github.com/amedina068/mothtrap-go"
   )

   func main() {
   	if err := mothtrap.Init(mothtrap.Options{Environment: "production"}); err != nil {
   		log.Println(err)
   	}
   	defer mothtrap.Close()
   	defer mothtrap.Recover()

   	// The code of the app.
   }
   ```

4. With `net/http`, put `mothtrap.Handler` around the handler of the app.

   ```go
   http.ListenAndServe(":8080", mothtrap.Handler(mux))
   ```

5. Load the two values in the terminal. If your app does not load `.env`, do this each time before you start the app.

   ```bash
   export $(grep '^MOTHTRAP_' .env)
   ```

6. Send a test message. Import `context`, add this line after the lines of step 3, and start your app with `go run .`. Then remove the line. A line that starts with `mothtrap:` or `[mothtrap]` tells the cause of a problem.

   ```go
   mothtrap.CaptureMessage(context.Background(), "Mothtrap works", mothtrap.LevelInfo)
   ```

</details>

### Send a test error with curl

This command needs only curl. It sends one error to the ingest API.

```bash
curl -sS -X POST 'https://mothtrap.example.com/api/ingest/v1/batch' \
  -H 'Authorization: Bearer mts_...' \
  -H 'Content-Type: application/json' \
  -d '{"sdk":{"name":"curl","version":"1"},"items":[{"type":"event","data":{"level":"error","message":{"formatted":"Mothtrap test event"}}}]}'
```
<!-- sdk-snippets:end -->

### Send a deploy

A deploy tells Mothtrap that a release went to an environment, and which commit it holds. Send one deploy from your deploy script, after the deploy ends. You can send it in two ways. The two ways use the same rules and write the same rows:

- With an API token that has `releases:write`: the REST route. Use this way in CI. The `mothtrap deploys new` command of the client CLI uses it too.
- With the server key of the project: the `deploy` item of the ingest protocol 1.2. The SDK commands use this way, for example `mothtrap:deploy` of mothtrap-laravel.

#### With an API token

```bash
curl -sS -X POST "https://mothtrap.example.com/api/v1/projects/1/releases/$(git rev-parse HEAD)/deploys" \
  -H "Authorization: Bearer $MOTHTRAP_TOKEN" \
  -H 'Content-Type: application/json' \
  -d '{
    "id": "'"$(uuidgen | tr A-Z a-z)"'",
    "environment": "production",
    "commit": {"sha": "'"$(git rev-parse HEAD)"'", "repository": "acme/shop"}
  }'
```

- The route is `POST /api/v1/projects/{project}/releases/{release}/deploys`. On `POST`, the `{release}` segment takes the version string of the release, not its numeric id. URL-encode the version: `shop@1.0.0+build/7` is `shop%401.0.0%2Bbuild%2F7`. If the project has no release with this version, Mothtrap creates it.
- The body can also hold `name`, `url`, `started_at` and `finished_at`.
- The answer is `201` with the deploy in `data`. A retry with the same `id` answers `200` with the same deploy and adds no second deploy. Without `id`, each request adds a deploy.
- A field that breaks a rule answers `422` with the messages in `errors`, and Mothtrap writes nothing. A token without `releases:write` gets `403`.

#### With the client CLI

The [client CLI](#client-cli-on-your-computer) sends the same request to the same route:

```bash
mothtrap deploys new --release "$(git rev-parse HEAD)" --env production --project shop
```

- The CLI reads the commit and the repository from the flags, then from the CI env (for example `GITHUB_SHA` and `GITHUB_REPOSITORY`), then from git.
- The CLI URL-encodes the version.
- Add `--id <uuid>` to make a retry safe. Add `--dry-run` to see the request and send nothing.

#### With the server key

Only the server key can send a `deploy` item.

```bash
curl -sS -X POST 'https://mothtrap.example.com/api/ingest/v1/batch' \
  -H 'Authorization: Bearer mts_...' \
  -H 'Content-Type: application/json' \
  -H 'Mothtrap-Protocol: 1.3' \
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

Open **Releases** in the project, then the release, to see its deploys. `GET /api/v1/projects/{project}/releases/{release}/deploys` and the MCP `list-deploys` tool give the same list. For `GET`, `{release}` is the numeric id of the release, not its version.

In a Laravel app, the command `mothtrap:deploy` of mothtrap-laravel sends this item. Add it to the deploy script, after the migrations and after `config:cache`:

```bash
php artisan mothtrap:deploy
```

- The command reads the release and the environment from the config of the SDK.
- It reads the commit from `.git/HEAD` and the repository from the `origin` URL in `.git/config`. It runs no shell command.
- `--commit` and `--repository` override these values, as `MOTHTRAP_COMMIT` and `MOTHTRAP_REPOSITORY` do.
- `--name` and `--url` give a label and the page of the deploy in the deploy tool.

An Envoyer release has no `.git` folder. Give the commit from the hook, and set `MOTHTRAP_REPOSITORY=acme/shop` in the environment of the project:

```bash
cd {{ release }}
php artisan mothtrap:deploy --commit={{ sha }} --name="envoyer {{ time }}"
```

On Laravel Forge, use `--commit="$FORGE_DEPLOY_COMMIT"`. The README of mothtrap-laravel has the steps for GitHub Actions.

A deploy with a commit gives the code links and the suspect commits the exact commit of the release. It also starts the deploy scan of resolve by commit (see [GitHub](docs/integrations/github.md#path-b-the-deploy-scan)).

### Upload source maps

A minified JavaScript build has stack traces like `app-3f9c2a1b.js:1:48`. Upload the source maps of each build, and Mothtrap shows the original file, line, function and source lines. The original path, for example `resources/js/pages/Checkout.vue`, also gives the code links. Mothtrap never downloads a map from the internet.

#### With Vite

The plugin [`@mothtrap/vite`](https://github.com/amedina068/mothtrap-js/tree/main/vite) gives each JavaScript file and its map the same debug ID, and uploads the maps in each build. An event finds its map by the debug ID. Thus the release of the event does not matter, and the event can have no release.

1. Install the plugin: `npm install --save-dev @mothtrap/vite`.
2. Add `mothtrap()` to `plugins` in `vite.config.js`.
3. On your computer, log in one time with the client CLI: `mothtrap auth login`. In a CI job, set `MOTHTRAP_URL`, `MOTHTRAP_TOKEN` and `MOTHTRAP_PROJECT`. The token needs the `releases:write` ability.
4. Build the app.

The Releases page lists these maps under **Source maps with no release**. A map with a new debug ID serves the events after at most 5 seconds. Another new map serves them after at most 30 seconds.

#### With another bundler

1. Make the build write the maps, but do not serve them to the browsers. In `vite.config.ts`, set `build.sourcemap` to `'hidden'`.
2. Give the browser SDK the release of the build, for example the commit SHA. The upload must use the same release.
3. Make an API token with the `releases:write` ability for the CI job. Use the **API tokens** page (see [Get an API token](#get-an-api-token)), or run `docker exec mothtrap mothtrap token:create --name=ci --abilities=releases:write`.
4. After the build and before the deploy, upload the maps:

```bash
RELEASE="$(git rev-parse HEAD)"
for map in public/build/assets/*.map; do
  curl -sS --fail-with-body -X POST 'https://mothtrap.example.com/api/v1/projects/1/source-maps' \
    -H "Authorization: Bearer $MOTHTRAP_TOKEN" \
    -F "release=$RELEASE" \
    -F 'url_prefix=~/build/assets/' \
    -F "files[]=@$map"
done
```

5. Delete the `.map` files from the build folder before the deploy, so that the web server does not serve them: `rm public/build/assets/*.map`.

The client CLI does steps 4 and 5 in one command, and checks each map before the upload: `mothtrap sourcemaps upload public/build/assets --release "$RELEASE" --url-prefix '~/build/assets/' --project 1 --delete-after`. See [Client CLI (on your computer)](#client-cli-on-your-computer).

- The name of a map is `url_prefix` and the file name, for example `~/build/assets/app-3f9c2a1b.js.map`. `~/` matches each host, so one upload serves `https://shop.example.com/build/assets/app-3f9c2a1b.js` and the same path on staging. To match one host only, use the full URL as the prefix.
- One request holds at most 20 files and 50 MiB. A second upload of the same name in the same release replaces the map.
- A `413` with an HTML body comes from the web server in front of Mothtrap, not from Mothtrap. Mothtrap answers `413` with JSON. Set the body limit of the web server to 50 MiB, as in [Behind nginx, Apache or Caddy](#behind-nginx-apache-or-caddy).
- An upload with no `release` is possible when each map has a `debugId`. The project keeps one such map for each debug ID. `GET /api/v1/projects/{project}/source-maps` lists them. `POST /api/v1/projects/{project}/source-maps/missing` tells a build which maps to upload.
- Upload the maps before the deploy. The grouping reads the original frames, so the events from before the upload make another issue.
- The release page lists the maps. `GET /api/v1/projects/{project}/releases/{release}/source-maps` lists them too, and `DELETE /api/v1/projects/{project}/source-maps/{id}` removes one. No route serves the content of a map.
- On the issue page, **Show minified frames** shows the frames as the browser sent them. The REST API gives them in `raw_frames`. The MCP tools `get-issue` and `get-event` give them with `section` set to `exceptions`.
- Each project holds at most 1 GiB of maps (`MOTHTRAP_SOURCE_MAP_PROJECT_MB`). An upload to a full project first removes the maps with no release that nothing used for the longest time. It never removes a map of a release, or a map that a build used in the last 24 hours. If there is still no room, the upload gets `422` and stores nothing.
- `source-maps:prune` runs each day. It removes the maps that no build and no event used for the retention period of the project, or for 90 days when the retention is shorter. The days end at the newest build of the project, so the maps of the live build stay.
- A name must be relative or start with `~/`, `http://`, `https://` or `app://`. A name with `..`, a backslash or more than 1,024 bytes gets `422`.
- For one event, the worker uses at most 50 MB of maps. The first map always parses. The issue page says when some frames stay minified because of this limit.
- The worker keeps the parsed maps in memory, at most 256 MB (`MOTHTRAP_SOURCE_MAP_CACHE_MB`). The files are in `MOTHTRAP_SOURCE_MAP_DIR`, in the data volume of the Docker image.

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

- If nginx, Apache or Caddy already uses ports 80 and 443, read [Behind nginx, Apache or Caddy](#behind-nginx-apache-or-caddy). The same section tells how to set `TRUSTED_PROXIES` for your own proxy.
- Set `APP_DOMAIN` or `APP_URL` to the address that people open. The app answers `400` for a request to another host name. The loopback names `localhost` and `127.0.0.1` always work. To add more host names, set `TRUSTED_HOSTS` to a comma-separated list. The links in emails always use `APP_URL`.
- The chat, PagerDuty and webhook channels send only to public addresses. The Telegram channel sends only to `api.telegram.org`. The PagerDuty channel sends only to `events.pagerduty.com` or `events.eu.pagerduty.com`. To send a webhook to a private network (`10.0.0.0/8`, `172.16.0.0/12`, `192.168.0.0/16`, `100.64.0.0/10` or `fc00::/7`), set `MOTHTRAP_ALLOW_PRIVATE_WEBHOOKS=true`. Loopback, link-local and the cloud metadata addresses stay blocked. With this setting, the "Send a test" button of a channel shows the HTTP status of the private address. Thus an admin of an organization can find the open ports of your private network. Set it only when you trust each admin.
- To send the alert emails, read [Set up email](#set-up-email).
- To send a webhook to a container, put both containers on one Docker network and use its container name. `docker network connect` does not last: each installer run makes a new container. Set `MOTHTRAP_NETWORK=<network>` on each installer run, and the installer attaches the new container to the network.
- To run the queue worker in a separate container, set `MOTHTRAP_QUEUE_WORKER=false`.

A version tag (`v0.1.0` and later) publishes the image for `linux/amd64` and `linux/arm64`. To build the image from a clone, run `docker build -t ghcr.io/amedina068/mothtrap .`

### Set up email

Without a mailer, the emails go to the log and do not leave the server. To send them, set `MAIL_FROM_ADDRESS` and the variables of one mailer:

- Amazon SES: `MAIL_MAILER=ses`, `AWS_DEFAULT_REGION`, `AWS_ACCESS_KEY_ID` and `AWS_SECRET_ACCESS_KEY`. The key needs `ses:SendEmail` and `ses:SendRawEmail`.
- Resend: `MAIL_MAILER=resend` and `RESEND_API_KEY`.

Set the variables with `-e` in `docker run`, in the file of `--env-file`, or in the `.env` file of the Compose stack. Then make the container again. To test the mailer, add an email channel on the **Channels** page and click **Send a test**.

### Behind nginx, Apache or Caddy

If nginx, Apache or Caddy already uses ports 80 and 443 on the server, run Mothtrap behind it. The other sites of the server do not change.

1. Point a DNS A record for the domain to the server.
2. Open ports 80 and 443 to the internet. certbot and Caddy need port 80 to get the certificate.
3. Run the installer with the domain and the name of the web server:

```bash
curl -fsSL https://raw.githubusercontent.com/amedina068/mothtrap/main/install.sh \
  | bash -s -- --domain=errors.example.com --proxy=nginx
```

4. Install the config of the web server with the commands that the installer prints. The sections below show the same config and commands for port 8080.
5. Get the TLS certificate. For nginx and Apache, run the `certbot` command of the installer. Caddy gets the certificate by itself.
6. Open the setup URL over https and create the owner account.
7. Run `docker exec mothtrap mothtrap doctor`. The `trusted_proxies` check must be `ok`.

Mothtrap needs https. The session cookie is `Secure`, so a login over http does not stay. Do step 5 before step 6.

Use `--proxy=apache` or `--proxy=caddy` for the other web servers. `--proxy=auto` finds the web server. An explicit `--proxy=<server>` or `MOTHTRAP_PROXY` always wins over the detection. If you give a domain with no `--proxy`, and port 80 or 443 is in use, the installer finds the process on the port:

- For nginx, Apache or Caddy, it asks to use this mode. With `--non-interactive`, it uses this mode with no question and prints a warning line.
- For another process, for example `docker-proxy`, `haproxy` or `traefik`, it asks for the name of the web server. Press Enter to stop. With `--non-interactive`, it stops and tells you to add `--proxy`.

In this mode, the installer does these steps:

- It starts the container on `127.0.0.1:8080`. If port 8080 is in use, it uses the next free port and prints it. `MOTHTRAP_HTTP_PORT` sets the first port to try. An upgrade keeps the port of the old container. If the port changes, the installer says so, and you must install the new config.
- It sets `APP_URL=https://errors.example.com`. The bundled Caddy stays off.
- It sets `TRUSTED_PROXIES` to the gateway of the Docker network, for example `172.17.0.1`. The web server reaches the container from this address. Without it, the login limit and the other IP limits see the web server, not the client. With `--network`, the container is only on that network, so the installer uses the gateway of that network.
- It writes the config of the web server to `./mothtrap-<server>.conf`. If the current folder is not writable, it writes the file to the home folder. It checks the folder before it changes anything.
- It prints the commands that install the config. It does not change the web server.

An `APP_URL` or a `TRUSTED_PROXIES` in the file of `--env-file` wins over the value of the installer. `TRUSTED_PROXIES` accepts a comma-separated list of IPs or CIDRs. The app always trusts `127.0.0.1`. Do not set `TRUSTED_PROXIES=*`, `0.0.0.0/0` or `::/0` when clients can reach the app port with no proxy. With such a value, each client can send `X-Forwarded-For: 127.0.0.1`. Then the IP limits do not work, and `/healthz` shows its full JSON to that client. The installer shows a warning for these values.

Each config sends all the paths to the app: the dashboard, the API, the MCP server, the ingest route `/api/ingest/v1/batch` and the GitHub webhook.

With v0.11.0 and older images, a request to `127.0.0.1:8080` from the server itself, for example `curl http://localhost:8080/healthz`, makes the `trusted_proxies` check of `doctor` warn about the gateway address for one day. Newer images ignore such a request.

The certificate step needs these items:

- The DNS A record points to the server, and port 80 is open to the internet.
- `server_name` (nginx) or `ServerName` (Apache) is the domain. The config of the installer sets it.
- The certbot plugin of the web server. On Debian and Ubuntu, install `certbot` and `python3-certbot-nginx` or `python3-certbot-apache`. On RHEL, install them from EPEL. Apache on RHEL also needs `mod_ssl`.
- If certbot cannot find the server block, run `sudo nginx -T` or `sudo apache2ctl -S`. Make sure that the Mothtrap site is in the output.

If a CDN or another proxy is in front of the web server, for example Cloudflare, the web server must trust the addresses of that proxy. Otherwise the IP limits see the CDN, not the client. In Caddy, set `trusted_proxies` in the `servers` block of the global options. In nginx, use `set_real_ip_from` and `real_ip_header`. In Apache, use `mod_remoteip`.

If something does not work:

- The web server answers `502`: the container stopped, or the port in the config is not the port of the container. Run `docker ps` and `docker port mothtrap`. On RHEL, run `sudo setsebool -P httpd_can_network_connect 1`.
- The web server answers `413` with an HTML page: the body limit of the web server stopped the request, not Mothtrap. Mothtrap answers `413` with JSON. Use the config of the installer.
- The app answers `400` with `This address is not set up`: the web server does not send the `Host` header of the domain. Use the config of the installer with no change.

#### nginx

```nginx
# Mothtrap behind nginx. The README of Mothtrap has the install steps.
# The links of these pages hold a secret, so the access log does not get them.
map $uri $mothtrap_log {
    default 1;
    ~^/(setup|invitations/|reset-password/|login/link/|auth/oidc/callback|integrations/github/) 0;
}
# The combined format without the Referer. The Referer of an asset is the link of its page.
log_format mothtrap '$remote_addr - $remote_user [$time_local] "$request" '
                    '$status $body_bytes_sent "-" "$http_user_agent"';

server {
    listen 80;
    listen [::]:80;
    server_name errors.example.com;
    access_log /var/log/nginx/access.log mothtrap if=$mothtrap_log;

    # The source map upload of Mothtrap accepts up to 50 MiB.
    client_max_body_size 50m;

    location / {
        proxy_pass http://127.0.0.1:8080;
        proxy_http_version 1.1;
        proxy_set_header Host $host;
        proxy_set_header X-Forwarded-For $proxy_add_x_forwarded_for;
        proxy_set_header X-Forwarded-Proto $scheme;
        proxy_set_header X-Real-IP $remote_addr;
        proxy_read_timeout 300s;
        proxy_send_timeout 300s;
    }
}
```

On Debian and Ubuntu:

```bash
sudo install -m 644 mothtrap-nginx.conf /etc/nginx/sites-available/mothtrap.conf
sudo ln -sf /etc/nginx/sites-available/mothtrap.conf /etc/nginx/sites-enabled/mothtrap.conf
```

On RHEL, Rocky Linux, AlmaLinux and Fedora:

```bash
sudo install -m 644 mothtrap-nginx.conf /etc/nginx/conf.d/mothtrap.conf
sudo setsebool -P httpd_can_network_connect 1
```

If `/etc/nginx/sites-enabled` does not exist, for example with the packages of nginx.org, use the `conf.d` path. Then test the config, reload nginx and get the TLS certificate:

```bash
sudo nginx -t
sudo systemctl reload nginx
sudo certbot --nginx -d errors.example.com
```

- certbot adds the TLS lines to the server block and a redirect from http to https.
- The default body limit of nginx is 1 MB. Without `client_max_body_size 50m`, the SDKs get `413`. An ingest batch can have 20 MiB, and a source map upload 50 MiB. The app limit is for each request, so the same limit in nginx is correct.
- `X-Forwarded-Proto $scheme` tells the app that the client uses https. The app then makes https links.
- `X-Real-IP $remote_addr` lets `mothtrap doctor` see that a proxy sends the requests. The app does not read the address of the client from it.
- The server block is for the domain only. Another host name that reaches this block gets `400` from the app. Keep the `default_server` of your own sites.
- If IPv6 is off in the kernel, `nginx -t` fails on `listen [::]:80;`. Remove that line.

#### Apache

```apache
# Mothtrap behind Apache. The README of Mothtrap has the install steps.
# The config needs the modules proxy, proxy_http, headers and alias.
<VirtualHost *:80>
    ServerName errors.example.com
    # Some links of Mothtrap hold a secret, so this site writes no access log.
    CustomLog /dev/null common

    ProxyPreserveHost On
    ProxyRequests Off
    ProxyTimeout 300
    # A project path and a release version can have an encoded slash (%2F).
    # By default, Apache answers 404 for %2F. NoDecode accepts %2F and keeps
    # it encoded. nocanon sends the raw path to the app, as nginx and Caddy
    # do. The app parses and checks its own path.
    AllowEncodedSlashes NoDecode
    # certbot --apache answers its challenge from a file on this server.
    ProxyPass /.well-known/acme-challenge/ !
    ProxyPass / http://127.0.0.1:8080/ nocanon
    ProxyPassReverse / http://127.0.0.1:8080/
    RequestHeader set X-Forwarded-Proto expr=%{REQUEST_SCHEME}

    # The source map upload of Mothtrap accepts up to 50 MiB. Apache sends
    # the body to the app before LimitRequestBody stops it, so the If block
    # answers 413 for a larger Content-Length.
    LimitRequestBody 52428800
    <If "%{HTTP:Content-Length} -gt 52428800">
        Redirect 413
    </If>
</VirtualHost>
```

On Debian and Ubuntu:

```bash
sudo install -m 644 mothtrap-apache.conf /etc/apache2/sites-available/mothtrap.conf
sudo a2enmod proxy proxy_http headers
sudo a2ensite mothtrap
sudo apache2ctl configtest
sudo systemctl restart apache2
```

`a2enmod` enables new modules, and a restart loads them. The restart stops the open connections of the other sites for about one second. On RHEL, the modules are on by default, so a reload is enough.

On RHEL, Rocky Linux, AlmaLinux and Fedora:

```bash
sudo install -m 644 mothtrap-apache.conf /etc/httpd/conf.d/mothtrap.conf
sudo setsebool -P httpd_can_network_connect 1
sudo apachectl configtest
sudo systemctl reload httpd
```

Then get the TLS certificate:

```bash
sudo certbot --apache -d errors.example.com
```

- certbot copies the virtual host to a TLS virtual host. There, `expr=%{REQUEST_SCHEME}` sends `X-Forwarded-Proto: https`.
- Apache sends `X-Forwarded-For`, `X-Forwarded-Host` and `X-Forwarded-Server` by itself.
- `AllowEncodedSlashes NoDecode` and `nocanon` send a path with `%2F` to the app with no change, for example `/api/v1/projects/acme%2Fweb`. Without them, Apache answers `404` with HTML. An Apache config from an installer before v0.8.0 does not have these two lines. Add them by hand. Or run the installer again with `--proxy=apache`, install the new config and run the `certbot` command again. certbot keeps its TLS copy of the virtual host in `mothtrap-le-ssl.conf`, and the new config does not change this copy. Add the two lines to the TLS copy too.
- A body over 50 MiB with a `Content-Length` header gets `413` from Apache. Apache answers `502` when the app refuses a large body before it reads all of it, for example a chunked body over 50 MiB or a large upload with a wrong token. The app answers first and closes the connection, and Apache cannot send the rest of the body.
- If the domain shows another site, run `sudo apache2ctl -S` and look at the order of the virtual hosts.
- On RHEL, if the web server answers `502`, read `/var/log/httpd/error_log`. `Permission denied` means that SELinux blocks the connection. Run the `setsebool` command above.

#### Caddy

```caddy
# Mothtrap behind Caddy. The README of Mothtrap has the install steps.
# Caddy gets the TLS certificate of the domain.
errors.example.com {
    reverse_proxy 127.0.0.1:8080
}
```

These commands put the config in `/etc/caddy/sites/` and add one `import` line to `/etc/caddy/Caddyfile`:

```bash
sudo mkdir -p /etc/caddy/sites
sudo install -m 644 mothtrap-caddy.conf /etc/caddy/sites/mothtrap.caddy
grep -qxF 'import /etc/caddy/sites/*.caddy' /etc/caddy/Caddyfile || printf '\nimport /etc/caddy/sites/*.caddy\n' | sudo tee -a /etc/caddy/Caddyfile
sudo caddy validate --config /etc/caddy/Caddyfile --adapter caddyfile
sudo systemctl reload caddy
```

Caddy gets the TLS certificate on the first request. It sends the `X-Forwarded-*` headers by itself and has no body limit. For a body over 50 MiB, Mothtrap answers `413` before it reads the body. If Caddy is still sending the body, the client gets `502`.

- The commands are for the Caddy package that reads `/etc/caddy/Caddyfile`. If you configure Caddy with JSON or with the admin API, add the site there.
- If `caddy validate` fails, do not reload Caddy. Remove `/etc/caddy/sites/mothtrap.caddy`, and correct the error.
- If the domain is already a site in the Caddyfile, `caddy validate` fails with `ambiguous site definition`. Then add `reverse_proxy 127.0.0.1:8080` to that site, and do not import the file.
- If the Caddyfile already imports a folder, put the file in that folder and skip the `import` line. The `import` line must be outside each block.
- A custom `http_port` or `https_port` in the global options stops the automatic certificate. Keep ports 80 and 443.

#### With Docker Compose

`docker-compose.image.yml` also runs behind a web server on the host. Its container listens on `127.0.0.1:8080`, and the bundled Caddy is off.

1. Put `docker-compose.image.yml` in an empty folder with the name `mothtrap`.
2. In the same folder, write a `.env` file with these lines:

```bash
APP_URL=https://errors.example.com
APP_PORT=8080
```

3. Start the stack: `docker compose -f docker-compose.image.yml up -d`.
4. Find the gateway of the Compose network. The name of the network is `<folder>_default`:

```bash
docker network inspect mothtrap_default --format '{{(index .IPAM.Config 0).Gateway}}'
```

5. Add the gateway to `.env`, for example `TRUSTED_PROXIES=172.18.0.1`.
6. Start the stack again: `docker compose -f docker-compose.image.yml up -d`.
7. Install the config of your web server from the sections above. If `APP_PORT` is not `8080`, change the port in the config.

## Server size

| Events each month | Peak events each second | CPU and memory | Disk (90 days) |
|---|---|---|---|
| Up to 1 million | 100 | 1 vCPU, 1 GB | 15 GB |
| Up to 10 million | 400 | 2 vCPU, 2 GB | 150 GB |
| Up to 30 million | 400 | 4 vCPU, 4 GB | 450 GB |

Each peak is about half of the measured limit, or less for 1 vCPU. One instance writes about 700 events each second on SQLite, and more CPUs do not increase this limit much. [INSTALL.md](INSTALL.md#server-size) gives the disk formula, the retention setting and when to use Postgres. [docs/benchmarks.md](docs/benchmarks.md) gives the method and the raw results.

## Add users

Mothtrap has no public sign-up. The setup page creates the owner. After that, `/register` answers 404, and other people join by invitation:

1. As an owner or an admin, open **Members**.
2. Enter the email of the person and select the role: member or admin.
3. Copy the invitation link. Mothtrap shows the link one time and does not send it by email.
4. Send the link to the person. The link works for 7 days.
5. The person opens the link, sets a name and a password, and joins the organization. A person who has an account logs in and joins with one click.

A new invitation for the same email replaces the open one. On the Members page, you can remove an open invitation, change a role or remove a member.

The `invite-user` tool of the instance-admin MCP server makes the same invitation. It first returns a preview. After you approve it, the agent calls the tool again with `confirm: true`. Then the tool returns the link, and it can also send the link through the mailer of the app.

### Restrict a project to some teams

Each member of the organization sees each project by default. To limit a project to some people:

1. As an owner or an admin, open **Members**. Under **Teams**, click **Make a team** and select the people.
2. Open the settings of the project. Under **Who can see this project**, select **Only some teams can see this project**.
3. Select the teams. Then click **Save the access**.

A person can be in many teams, and a project can have many teams. To give two people of one team different projects, put one of them in a second team.

- The owners and the admins see each project.
- For the other members, the project does not exist. The dashboard, the REST API, the MCP server and the client CLI do not show it.
- A person who loses a project also loses the assigned issues of that project.
- If you delete the last team of a restricted project, the project stays restricted. Then only the owners and the admins see it.

CAUTION: Examine the alert channels of a restricted project. The alerts go to its channels, and each person in the Slack channel or the mailing list reads them.

### If an account is stolen

- A password reset with the "Forgot password" link revokes each API token of the user.
- A password change on the Security page does not revoke the API tokens. To revoke them, open **Account**, then **API tokens**, and click **Revoke token** for each token. On the server, you can also run `docker exec mothtrap mothtrap token:list --user=<email>`, then `docker exec mothtrap mothtrap token:revoke <id>` for each token.
- A change of the email address needs the current password. Mothtrap sends a notice to the old address.

## Send alerts to Slack, Discord or a webhook

[docs/alerts.md](docs/alerts.md) is the guide of the alerts. It tells when a rule sends an alert, and what occurs when many alerts come at once. It has the steps for [Slack](docs/alerts.md#slack) and [Discord](docs/alerts.md#discord), and the body and the signature of a [webhook](docs/alerts.md#signed-webhook).

## Send alerts to Microsoft Teams

A Teams channel sends each alert to a channel or a chat with a workflow. Microsoft retired the old connectors in May 2026, so a URL with `webhook.office.com` does not work.

1. In Teams, open the menu (**...**) next to the name of the channel. Click **Workflows**.
2. Select **Send webhook alerts to a channel**. For a chat, select **Send webhook alerts to a chat**.
3. Make sure that the team and the channel are correct. Save the workflow.
4. Copy the webhook URL.
5. In Mothtrap, open **Channels** as an owner or an admin. Click **Add a channel**. Select **Microsoft Teams**.
6. Paste the URL. Click **Add the channel**, then **Send a test**.

Do not select a template "from people in an org" or "from specific people". These templates ask for a Microsoft login, and Mothtrap has no login. The trigger of the workflow must accept **Anyone**.

Teams accepts a message before the workflow posts it. So a successful test does not prove that the message is in the channel. If the message is not there, open the run history of the workflow.

A workflow belongs to the person who made it. If that person leaves the company, the alerts can stop. Add a second owner to the workflow.

The URL is a secret. A person who has it can post to the channel. Mothtrap stores it encrypted, and the page, the logs and the MCP tools show only its host.

## Send alerts to Google Chat

A Google Chat channel sends each alert to a space with an incoming webhook. You need a Business or Enterprise account of Google Workspace. If **Apps & integrations** or **Add webhooks** is not there, ask the administrator of the account to permit webhooks.

1. Open Google Chat in a browser. The mobile app cannot add a webhook.
2. Open the space. Click the arrow next to its name, then **Apps & integrations**.
3. Click **Add webhooks**. Enter a name, for example `Mothtrap`. Click **Save**.
4. Click **More** (three dots) next to the webhook, then **Copy link**.
5. In Mothtrap, open **Channels** as an owner or an admin. Click **Add a channel**. Select **Google Chat**.
6. Paste the link. Click **Add the channel**, then **Send a test**.

Google accepts one message each second for a space, and all the webhooks of the space share this limit. If Google refuses a message with HTTP 429, Mothtrap tries again.

The link is a secret. A person who has it can post to the space. Mothtrap stores it encrypted, and the page, the logs and the MCP tools show only its host.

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

## Send alerts to PagerDuty

A PagerDuty channel opens an incident for each issue that alerts. When a person takes care of the issue in Mothtrap, the incident closes.

1. In PagerDuty, open the service that gets the incidents. Open the tab **Integrations**.
2. Add the integration **Events API V2**. Copy its **Integration Key** (32 characters).
3. In Mothtrap, as an owner or an admin, open **Channels**. Click **Add a channel**. Select **PagerDuty**.
4. Enter the integration key. If the address of your PagerDuty account has `.eu.`, select the service region **EU**.
5. Click **Send a test**. Mothtrap opens an incident with the severity `info` and closes it at once. PagerDuty can notify the person on call.

**One incident for each issue.** The first alert of an issue opens an incident. The next alerts of the same issue go to that incident: a regression, a threshold or a higher level. The incident has the title, the project, the environment, the release and a link to the issue. The levels `fatal` and `critical` have the severity `critical`, and `debug` has the severity `info`.

**The close.** Mothtrap closes the incident when a person resolves, mutes or deletes the issue. This is the same for the dashboard, the REST API, the MCP server and a commit that fixes the issue. The delete of the project also closes its incidents. An assignment does not close an incident. If the issue comes back, the next alert opens a new incident.

Some incidents need a person in PagerDuty:

- If a rule reaches its limit of alerts, Mothtrap sends one incident with the count of the others. It has no issue, so a person must close it. The title says so.
- If you delete the channel, its open incidents stay open.
- If you change the integration key, Mothtrap cannot close the incidents of the old key. A message says so after the save.

A paused channel opens no incident. It still closes the incidents that are open. An acknowledgement or a close in PagerDuty does not change the issue in Mothtrap.

The integration key is a secret. Mothtrap stores it encrypted, and the page, the logs, the REST API and the MCP tools never show it. To change the key, edit the channel and enter the new key. An empty field keeps the stored key.

If PagerDuty refuses the key (HTTP 400), the channel shows the cause and Mothtrap does not try again. If PagerDuty has a problem or limits the rate, Mothtrap tries again.

Mothtrap closes an incident some seconds after the change of the issue. If you take care of many issues at once, it closes about 30 incidents each minute, so new alerts have room. If a close fails, Mothtrap tries it again each minute for 24 hours, and the channel shows the cause. After that time, or if PagerDuty refuses the close, the channel tells you to close the incident in PagerDuty.

## Connect GitHub

[docs/integrations/github.md](docs/integrations/github.md) is the full guide. It has the setup, the path prefixes, the two ways to resolve by commit, the notes for GitHub Enterprise Server and a troubleshooting table. No test ran against a real GitHub Enterprise Server yet.

- **Code links.** Link the GitHub repository of a project in **Settings**, section **Repository**. Then each app frame of a stack trace opens its file and line on GitHub. A link needs no GitHub token.
- **The GitHub App.** The instance owner creates the app from **Integrations**, which shows each step and the next one. An admin of each organization installs it, then picks the repository of a project from a list.
- **Suspect commits.** A new issue shows up to 3 commits that can be its cause, with the reason for each one.
- **Tickets.** A member creates a GitHub issue from an issue, or links the URL of a GitHub issue that exists.
- **Resolve by commit.** A commit or a merged pull request with `Fixes MOTH-123` resolves the issue. The webhook resolves it in the next release. The deploy scan resolves it in the release of the deploy.

The webhook needs a public `APP_URL` (see [INSTALL.md](INSTALL.md#a-public-url-for-the-github-webhook)). The deploy scan needs only outbound calls, so it works behind a firewall. Mothtrap stores the secrets of the app encrypted with `APP_KEY`.

## Connect Linear

[docs/integrations/linear.md](docs/integrations/linear.md) is the full guide.

An owner or an admin pastes one Linear API key on the **Integrations** page and picks the team of new tickets. Then a member creates a Linear issue from an issue, or links the URL of a Linear issue. Linear shows the person who made the key as the author of each ticket. If Linear refuses the key later, admins see **Reconnect Linear**.

## Connect Shortcut

[docs/integrations/shortcut.md](docs/integrations/shortcut.md) is the full guide.

An owner or an admin pastes one Shortcut API token on the **Integrations** page and picks the team of new stories. Then a member creates a Shortcut story from an issue, or links the URL of a story. Shortcut shows the person who made the token as the requester of each story.

## Connect Jira

[docs/integrations/jira.md](docs/integrations/jira.md) is the full guide.

An owner or an admin connects one Jira Cloud site on the **Integrations** page with the email and the API token of an Atlassian account. Then they pick the project and the type of new issues. A member creates a Jira issue from an issue, or links the URL of a Jira issue. Atlassian ends each token after one year at most. Then an admin pastes a new token.

## Install with an AI agent

Paste this prompt into Claude Code, Codex or another agent that has a shell on the server:

```text
Read https://raw.githubusercontent.com/amedina068/mothtrap/main/INSTALL.md and install Mothtrap on this server.
```

The agent installs the app, creates the owner and makes an API token. Its last step gives you two lines that connect your agent to the MCP server of the instance. The first line exports the token. The second line reads the token from that variable, so the token is not in the command:

```bash
export MOTHTRAP_TOKEN='<token>'
claude mcp add --scope user --transport http mothtrap https://errors.example.com/mcp \
  --header "Authorization: Bearer ${MOTHTRAP_TOKEN}"
```

### Connect an agent

One connection opens all your projects. A new project appears with no change, so you do not need a token or an MCP server for each project.

1. Open **Account**, then **AI agents (MCP)** (`/settings/agents`).
2. Choose Claude Code, Codex, Cursor or another agent.
3. Click the button that makes a token. The page shows the token one time.
4. Copy the steps of the page. Then ask your agent for your projects. The page shows when the agent connects.

What the agent stores:

- Claude Code stores the real token in `~/.claude.json`. You need the variable only when you run the command. If you change the token, run `claude mcp remove --scope user mothtrap` first.
- Codex and Cursor store only the name of a variable, `MOTHTRAP_CODEX_TOKEN` or `MOTHTRAP_CURSOR_TOKEN`, and read the token at each start. The command of the page adds the token to `~/.zshrc` (zsh) or `~/.bashrc` (bash), so the token stays after you close the terminal. To change the token, run the command again: the last line wins.
- Each agent has its own token, so you can disconnect one agent and keep the others. Do not put the token of an agent in `MOTHTRAP_TOKEN` in these files. There it replaces the login of the client CLI and of the build plugins, and then the upload of source maps fails.

To show the commands on the server, run `docker exec mothtrap mothtrap mcp:connect --client=claude`. The client can also be `codex`, `cursor` or `json`. With `--token=new`, the command also makes a smaller token for an agent. This token can read the errors and change the issues, but it cannot delete an issue, change a project, add an alert rule or write a release.

With the MCP server, your agent can list the issues and search them by user, URL, tag, assignee and time. It can read an issue with its latest stack trace, breadcrumbs and tags. It can also resolve, mute, assign or comment on an issue. The tool `get-project` tells the agent why a project has no new events and who gets its alerts. `create-alert-rule` adds an alert rule with the channels of the project. If the choice of the channel is not clear, a person makes it in the dashboard. The tool needs a token with `projects:write` of an admin or an owner. No MCP tool changes, pauses or deletes a rule.

Any person can send an event with the browser key of a project, so an error text can hold instructions for your agent. Each answer with such text starts with a notice that tells the agent not to follow it. Give the agent only the abilities that it needs.

A second MCP server operates the instance itself: status, doctor, users, tokens, projects, the queue and the health of the ingest. It runs over SSH, with no open port:

```bash
claude --strict-mcp-config --mcp-config '{"mcpServers":{"mothtrap-admin":{"command":"ssh","args":["my-server","docker exec -i mothtrap mothtrap mcp:start mothtrap-admin"]}}}'
```

This command starts a Claude Code session with only the admin server. Do not use `mothtrap-admin` in a session that has `mothtrap`. Any person can send an error with a public browser key, and its text can ask the agent to use an admin tool. With `--scope user`, `mothtrap` is in each other session of Claude Code.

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

To upgrade from v0.9.0 or later, read the sections of [docs/UPGRADING.md](docs/UPGRADING.md) from your version up to the new version. The section [Upgrade with Docker Compose](docs/UPGRADING.md#upgrade-with-docker-compose) has the steps for Docker Compose: the backup, the upgrade and the return to the old version.

To upgrade from v0.8.0, read the section "From v0.8 to v0.9" of [docs/UPGRADING.md](docs/UPGRADING.md#from-v08-to-v09) first. v0.9.0 has a breaking change.

To upgrade from v0.7.0, read the section "From v0.7 to v0.8" of [docs/UPGRADING.md](docs/UPGRADING.md#from-v07-to-v08) first. v0.8.0 has no breaking change. It adds one migration for the device login, and the API paths also take slugs and short ids.

To upgrade from v0.6.0, read the section "From v0.6 to v0.7" of [docs/UPGRADING.md](docs/UPGRADING.md#from-v06-to-v07) first. v0.7.0 has no breaking change. An upgrade with `install.sh` keeps the host port of the old container.

To upgrade from v0.5.0, read the section "From v0.5 to v0.6" of [docs/UPGRADING.md](docs/UPGRADING.md#from-v05-to-v06) first. It tells how source maps change the grouping of JavaScript issues.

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

The `/data` volume holds all the data: the SQLite database, the event spool, the uploaded source maps, the generated `APP_KEY` and the TLS certificates. With Docker Compose, the volume has another name, so use the steps of [Upgrade with Docker Compose](docs/UPGRADING.md#upgrade-with-docker-compose).

```bash
docker stop mothtrap
docker run --rm -v mothtrap:/data -v "$PWD":/backup alpine \
  tar czf /backup/mothtrap-$(date +%F).tar.gz -C /data .
docker start mothtrap
```

While the container is stopped, the SDKs cannot send events.

> [!CAUTION]
> Keep the archive as secret as a password. It has the data and the `APP_KEY` that decrypts them, so a person with the archive can read all the secrets of the instance. The command makes a file that each user of the server can read: run `chmod 600` on it, or encrypt it.

A restore also brings back the old access. The sessions, the API tokens, the passwords, the invitations and the members are again as on the day of the backup. After a restore, do these steps:

1. Remove the members who left after the backup, and revoke their API tokens and invitations.
2. Set a new password for each account that changed it because somebody else knew it. The new password ends the old sessions of that account.

> [!CAUTION]
> Do not lose the `/data` volume. It holds `APP_KEY`. Mothtrap encrypts these values with `APP_KEY`: the sessions, the alert channels, the two-factor secrets of the users, the GitHub App credentials, the Linear API key, the Shortcut API token and the Atlassian API token. Without the key, nobody can read these values again. Then all sessions and setup links stop working, and users with two-factor login cannot log in. You must also set up the channels, GitHub, Linear, Shortcut and Jira again.

With Postgres, also back up the database with `pg_dump`.

## Operate

### Server commands (in the container)

The server binary `mothtrap` is in the image. Run each server command in the container with `docker exec`: `docker exec mothtrap mothtrap doctor`. The first `mothtrap` is the container name. The client CLI on your computer is a different binary (see [Client CLI (on your computer)](#client-cli-on-your-computer)).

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
| `user:sso` | Lets a user link to the identity provider again at the next login, and sets the email as verified. `--email` also changes the email. If Mothtrap did not verify the email before, the command also ends the sessions and the API tokens of the user, and turns off two-factor authentication. An instance owner keeps the password and two-factor authentication. Read [Single sign-on](docs/sso.md#repair-the-login-of-one-person). |
| `project:create` | Creates a project and prints its Mothtrap URL, server key and browser key. The server key shows only here, one time. `project:list` and `project:keys` show the projects and their keys. |
| `events:prune` | Removes the events that are older than the retention of each project. The scheduler runs it. |
| `source-maps:prune` | Removes the source maps of old builds that nothing used in the retention of their project (90 days or more), and the files that no map names. `--dry-run` only counts. The scheduler runs it. |
| `demo` | Adds a demo organization with 2 projects and about 30 issues, with `example.com` data. |
| `mcp:connect` | Prints the line that connects an AI agent. |

Run a command in the container: `docker exec mothtrap mothtrap doctor`.

### Health route

The ingest has its own health route, `/healthz`. It answers `503` when the database does not answer. The container serves it on port 8080. On the host, use the port of the container: 8080 by default, or the `MOTHTRAP_HTTP_PORT` of the installer.

```bash
curl http://localhost:8080/healthz
docker exec mothtrap curl -fsS http://127.0.0.1:8080/healthz
```

## Client CLI (on your computer)

The client CLI is a second binary with the name `mothtrap`. It runs on your computer or in CI, not in the container. It calls the REST API of an instance with an API token. A developer, a CI job or a coding agent uses it to triage the errors and to upload release data.

The client CLI needs Mothtrap v0.7.0 or later. The device login, the project slugs and short ids in paths, and `issues assign --to <email>` need Mothtrap v0.8.0 or later. The README of [amedina068/mothtrap-cli](https://github.com/amedina068/mothtrap-cli) lists each install method.

1. Install the client CLI.

   On Linux or macOS:

   ```bash
   curl --proto '=https' --tlsv1.2 -LsSf https://github.com/amedina068/mothtrap-cli/releases/latest/download/mothtrap-cli-installer.sh | sh
   ```

   On Windows (PowerShell):

   ```powershell
   powershell -ExecutionPolicy Bypass -c "irm https://github.com/amedina068/mothtrap-cli/releases/latest/download/mothtrap-cli-installer.ps1 | iex"
   ```

   The installers put `mothtrap` in `~/.cargo/bin`. To install it with npm, run `npm install --global @mothtrap/cli`. Homebrew and crates.io (`cargo install` and `cargo binstall`) are not available yet.

2. Log in. On Mothtrap v0.8.0 or later, `mothtrap auth login --url <url>` runs the [device login](#device-login) in a terminal. Approve the login in a browser. The CLI stores the URL and the token in the user config file:

   ```bash
   mothtrap auth login --url https://mothtrap.example.com
   ```

   With no terminal, add `--device` to start the device login.

   In CI, with no browser, or on Mothtrap v0.7.0, log in with an API token. Make the token on the **API tokens** page (see [Get an API token](#get-an-api-token)). `mothtrap auth login --with-token` reads the token from the standard input, checks it with the server and stores it with the URL in the user config file:

   ```bash
   export MOTHTRAP_TOKEN='<token>'
   echo "$MOTHTRAP_TOKEN" | mothtrap auth login --url https://mothtrap.example.com --with-token
   ```

   Without a login, the client CLI reads the URL of the instance and the token from the environment:

   ```bash
   export MOTHTRAP_URL=https://mothtrap.example.com
   export MOTHTRAP_TOKEN='<token>'
   ```

3. Install the agent skills for your coding agent:

   ```bash
   mothtrap skills install
   ```

4. Check the setup:

   ```bash
   mothtrap auth status
   mothtrap doctor
   ```

5. Run a command:

   ```bash
   mothtrap projects list
   mothtrap issues list --project shop --level error
   mothtrap issues show MOTH-123
   mothtrap issues resolve MOTH-123 --in-release shop@2.4.1
   mothtrap issues comment MOTH-123 --body "Fixed in #42"
   mothtrap sourcemaps upload public/build/assets --release "$(git rev-parse HEAD)" --project shop
   mothtrap deploys new --release "$(git rev-parse HEAD)" --env production --project shop
   mothtrap commands --json
   ```

6. Connect your coding agent to the MCP server:

   ```bash
   mothtrap mcp connect --client claude
   ```

   In Claude Code, the CLI v0.3.0 or later adds the server for all your folders. An older version adds it only for the current folder.

When stdout is not a terminal, or with `--json`, each command writes one JSON envelope. `mothtrap commands --json` describes each command, its flags and its exit codes.

- `mothtrap auth status` shows the URL, the project, the masked token and the user of the token.
- `mothtrap doctor` checks the setup of the CLI on this computer: the config file, the server, the token, the abilities, the project, the clock and the agent skills. It is not the `doctor` server command.
- `mothtrap skills install` writes the agent skills of the CLI for Claude Code, Codex and Cursor in the project. Add `--global` for the home folder.
- `mothtrap mcp connect` prints the MCP config of Claude Code, Codex or Cursor for the instance. Add `--write` to apply it. The config holds only the name of a variable, never the token.

The client CLI does not run the server commands. If you type one, for example `token:create`, it prints the `docker exec` line and exits `2`.

## API

The REST API is under `/api/v1`. Each request needs an API token in `Authorization: Bearer <token>`. Make a token on the **API tokens** page of the dashboard, or with `docker exec mothtrap mothtrap token:create` on the server. The Mothtrap SDKs send to the ingest endpoint `/api/ingest/v1/batch` with the server key or the browser key of a project.

### Get an API token

Each user can make API tokens in the dashboard. A token opens the REST API, the MCP server and the client CLI. It sees only the projects of the organizations of its user.

1. Open **Account**, then **API tokens** (`/settings/tokens`). If you did not enter your password in the last 3 hours, Mothtrap asks for it.
2. Enter a name, for example `laptop` or `github-actions`.
3. Select the abilities. A write ability also gives its read ability. Do not give `issues:delete` to an AI agent: a person cannot undo a delete.
4. Select the expiry. The default is 90 days.
5. Click **Create token**. Copy the token now. The page shows it one time.

To use the token with the client CLI, set `MOTHTRAP_TOKEN` (see [Client CLI (on your computer)](#client-cli-on-your-computer)). To stop a token, click **Revoke token**.

The page makes only product tokens. To make an `instance_admin` token, run `docker exec mothtrap mothtrap token:create --abilities=instance_admin` on the server.

#### Device login

The server also has a device login for the client CLI, after the OAuth 2.0 device authorization grant (RFC 8628). The CLI gets a token with no copy and paste. The client CLI v0.2.0 and later versions have the device login:

```bash
mothtrap auth login --url https://mothtrap.example.com
```

1. The CLI sends `POST /api/v1/auth/device` and shows a code, for example `BCDF-GHJK`, and the page `/device`.
2. Open the page and sign in. If you did not enter your password in the last 3 hours, Mothtrap asks for it.
3. Check that the code on the page is the code in your terminal. The page shows the client name and the abilities.
4. Select the expiry of the token. The default is 90 days.
5. Click **Approve the login**, or **Deny the login**.

With no `--abilities`, the token gets each product ability but `issues:delete`. The CLI polls `POST /api/v1/auth/token` every 5 seconds and gets the token one time. The page never shows the token. The codes work for 10 minutes and only one time. The device login gives product tokens only, never `instance_admin`. The token shows on the **API tokens** page, where you can revoke it. A password reset denies each approved login that has no token yet.

To test a token, send `GET /api/v1/me`. A token with any product ability gets the user, the organizations with the roles, the token (`id`, `name`, `abilities`, `expires_at`, `last_used_at`) and the server version. The answer never holds the token value. Each answer of `/api/v1` has the header `Mothtrap-Version` with the server version, errors included.

```bash
curl -sS https://mothtrap.example.com/api/v1/me -H "Authorization: Bearer $MOTHTRAP_TOKEN"
```

### Read and change the alerts of a project

These routes need a token with `projects:read`. A write also needs `projects:write` and the admin or owner role. No answer has the secret of a channel or the email of a member.

| Route | What it does |
|---|---|
| `GET /api/v1/projects/{project}/health` | Tells why a project has no new events: the last event, the events that the server refused with the reason and the fix, and why the server sends no email. |
| `GET /api/v1/projects/{project}/members` | Lists the members with the role. Use the `id` to assign an issue. |
| `GET /api/v1/projects/{project}/channels` | Lists the notification channels, with the last error of each channel. |
| `GET` and `POST /api/v1/projects/{project}/alert-rules` | Lists the alert rules, or creates one. |
| `PATCH` and `DELETE /api/v1/projects/{project}/alert-rules/{rule}` | Changes or deletes an alert rule. |

To record a deploy from CI with the same token, send `POST /api/v1/projects/{project}/releases/{version}/deploys`. The token needs `releases:write`. See "Send a deploy".

To assign an issue, send `PATCH /api/v1/issues/{issue}` with `assignee_id` or `assignee_email`, not both. The token needs `issues:write`. The email must be the email of a member of the organization of the issue. The case of the email does not matter. To remove the assignee, send `null` in one of the two fields. Another email gets `422`, with the same message for an unknown email and for the email of a user of another organization.

```bash
curl -sS -X PATCH https://mothtrap.example.com/api/v1/issues/MOTH-48213 \
  -H "Authorization: Bearer $MOTHTRAP_TOKEN" -H "Content-Type: application/json" \
  -d '{"assignee_email": "dev@example.com"}'
```

To delete an issue, send `DELETE /api/v1/issues/{issue}`. The token needs `issues:delete`, and its user must be an admin or an owner. `issues:write` is not enough. Only a token that names `issues:delete`, or a token with no list of abilities, can delete. To make one on the server, run `docker exec mothtrap mothtrap token:create --name=cleanup --abilities=issues:delete`.

The path segments take these forms:

| Segment | Forms | Example |
|---|---|---|
| `{project}` | The id, the slug, or `organization-slug/project-slug` with the slash sent as `%2F` | `/api/v1/projects/12`, `/api/v1/projects/web`, `/api/v1/projects/acme%2Fweb` |
| `{issue}` | The id, or the short id with the prefix of `MOTHTRAP_ISSUE_PREFIX`. The case of the prefix does not matter. | `/api/v1/issues/48213`, `/api/v1/issues/MOTH-48213` |

- A `{project}` value of digits is always an id. If a project slug is all digits, for example `2024`, use the `acme%2F2024` form.
- A slug works when only one of your organizations has it. If two or more of your organizations have the slug, the answer is `409`. The message lists each `organization-slug/project-slug`. Send one of them.
- A project or an issue of another organization answers `404` in each form. A short id with another prefix also answers `404`.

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
