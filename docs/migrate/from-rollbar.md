# Move from Rollbar to the Mothtrap SDKs

This guide moves an app from a Rollbar SDK to a Mothtrap SDK. It gives the Rollbar option names and the Mothtrap option names side by side.

Mothtrap v0.9.0 and later versions do not accept the Rollbar SDKs. v0.9.0 removed the Rollbar route (`POST /api/1/item/`). A request to this route gets the normal 404 of the app. If an app sends to Mothtrap with a Rollbar SDK, move the app before you upgrade the server to v0.9.0.

The Mothtrap SDKs are pre-1.0. Their options can change before 1.0. Each SDK needs Mothtrap v0.4.0 or later.

## Contents

- [The packages](#the-packages)
- [Before you start](#before-you-start)
- [Laravel: from rollbar-laravel](#laravel-from-rollbar-laravel)
- [Plain PHP: from rollbar-php](#plain-php-from-rollbar-php)
- [The browser, Vue and React: from rollbar.js](#the-browser-vue-and-react-from-rollbarjs)
- [Node.js and Python](#nodejs-and-python)
- [Deploy and make sure that it works](#deploy-and-make-sure-that-it-works)
- [Clean up, one week later](#clean-up-one-week-later)
- [The issues after the move](#the-issues-after-the-move)

## The packages

| Rollbar package | Mothtrap package | Key |
|---|---|---|
| `rollbar/rollbar-laravel` | `mothtrap/mothtrap-laravel` | Server key (`mts_`) |
| `rollbar/rollbar` (rollbar-php) | `mothtrap/mothtrap-php` | Server key (`mts_`) |
| `rollbar` (rollbar.js) in the browser | `@mothtrap/browser` | Browser key (`mtp_`) |
| `rollbar` (rollbar.js) in a Vue app | `@mothtrap/vue` and `@mothtrap/browser` | Browser key (`mtp_`) |
| `rollbar` (rollbar.js) in a React app | `@mothtrap/react` and `@mothtrap/browser` | Browser key (`mtp_`) |
| `rollbar` (rollbar.js) in Node.js | `@mothtrap/node` | Server key (`mts_`) |
| `pyrollbar` | `mothtrap` (Python) | Server key (`mts_`) |

The README of each SDK lists all its options:

- [mothtrap-laravel](https://github.com/amedina068/mothtrap-laravel#readme)
- [mothtrap-php](https://github.com/amedina068/mothtrap-php#readme)
- [@mothtrap/browser](https://github.com/amedina068/mothtrap-js/tree/main/browser#readme)
- [@mothtrap/vue](https://github.com/amedina068/mothtrap-js/tree/main/vue#readme)
- [@mothtrap/react](https://github.com/amedina068/mothtrap-js/tree/main/react#readme)
- [@mothtrap/node](https://github.com/amedina068/mothtrap-js/tree/main/node#readme)
- [mothtrap (Python)](https://github.com/amedina068/mothtrap-python#readme)

## Before you start

1. If the app sends to Mothtrap with a Rollbar SDK, keep the instance on a version from v0.4.0 to v0.8.x. Upgrade to v0.9.0 after the move. If the app sends to Rollbar, use Mothtrap v0.4.0 or later.
2. Open the project of the app. Open the Keys page.
3. Copy the browser key (`mtp_...`).
4. Get the server key (`mts_...`). The Keys page shows a server key one time only, when it is new or after a rotate. If you do not have the server key, rotate it, then copy the new key.
5. Find two or three open issues of the app that occur each day. You use them after the deploy, to make sure that the errors arrive from the Mothtrap SDK.

A project from before v0.4.0 got its server key from a migration, and nobody saw that key. Rotate the server key of such a project before you use it.

## Laravel: from rollbar-laravel

1. Install the package:

   ```sh
   composer require mothtrap/mothtrap-laravel
   ```

   Laravel finds the service provider and the `Mothtrap` facade. You do not edit `bootstrap/app.php` or `bootstrap/providers.php`.

2. Add the values to `.env` and to the secrets of the deploy:

   ```dotenv
   MOTHTRAP_URL=https://errors.example.com
   MOTHTRAP_KEY=mts_...
   MOTHTRAP_SEND_USER_EMAIL=true
   ```

   `MOTHTRAP_URL` is the base URL of the Mothtrap instance, with no `/api/1/`. `MOTHTRAP_SEND_USER_EMAIL=true` replaces `capture_email => true`. The default user resolver reads `Auth::user()`, so `person_fn` needs no replacement.

3. In `config/logging.php`, add the channel:

   ```php
   'mothtrap' => [
       'driver' => 'mothtrap',
       'level' => 'warning',
   ],
   ```

4. In `config/logging.php`, replace `rollbar` with `mothtrap` in the `channels` list of the `stack` channel. Remove `rollbar` from each other `channels` list too.

5. Do not copy `max_nesting_depth`. The SDK stops at depth 5 by default, and the server has the same limit.

6. Exceptions need no step. The package registers itself with the exception handler of Laravel. The log channel skips an exception that the handler already sent, so one error makes one event.

7. Set the release in the deploy script, before `config:cache`:

   ```sh
   export MOTHTRAP_RELEASE="$(git rev-parse --short HEAD)"
   ```

   Without this variable, the SDK reads the commit from `.git/HEAD`.

8. Run the test on the server or on staging:

   ```sh
   php artisan mothtrap:test
   ```

   The command prints the event ids and a link. Open the link. The test issue must be there.

The options of the `rollbar` channel and their Mothtrap replacements:

| rollbar-laravel | mothtrap-laravel |
|---|---|
| `access_token`, `ROLLBAR_TOKEN` | `MOTHTRAP_KEY`, the server key |
| `endpoint`, `ROLLBAR_ENDPOINT` | `MOTHTRAP_URL`, the base URL of the instance |
| `environment` | `MOTHTRAP_ENVIRONMENT`. The default is `APP_ENV`. |
| `code_version` | `MOTHTRAP_RELEASE`. The default is the commit of `.git/HEAD`. |
| `person_fn` | No setting. The default resolver reads `Auth::user()`. For other fields, call `Mothtrap::resolveUserUsing()`. |
| `capture_email` | `MOTHTRAP_SEND_USER_EMAIL` |
| `capture_username` | `MOTHTRAP_SEND_USER_NAME` |
| `capture_ip` | `MOTHTRAP_SEND_USER_IP` |
| `level` | `level` of the `mothtrap` channel |
| `scrub_fields` | `scrub_fields` in `config/mothtrap.php` |
| `check_ignore` | `before_send` in `config/mothtrap.php` |
| `max_nesting_depth` | No setting. The SDK stops at depth 5. |

To publish `config/mothtrap.php`, run `php artisan vendor:publish --tag=mothtrap-config`.

## Plain PHP: from rollbar-php

1. Install the package:

   ```sh
   composer require mothtrap/mothtrap-php
   ```

2. Set the URL and the server key in the environment:

   ```dotenv
   MOTHTRAP_URL=https://errors.example.com
   MOTHTRAP_KEY=mts_...
   ```

3. Replace `Rollbar::init([...])` with `Mothtrap::init([...])`, as early as possible in the app:

   ```php
   require __DIR__.'/../vendor/autoload.php';

   Mothtrap\Mothtrap::init([
       'environment' => 'production',
   ]);
   ```

   `init()` registers the handlers for uncaught exceptions, PHP errors and fatal errors. Each handler keeps the handler that the app had before.

4. Replace the calls of the Rollbar API:

   | rollbar-php | mothtrap-php |
   |---|---|
   | `Rollbar::log(Level::ERROR, $exception)` | `Mothtrap::captureException($exception)` |
   | `Rollbar::log(Level::WARNING, 'Text')` | `Mothtrap::captureMessage('Text', Level::Warning)` |
   | The `person` option | `Mothtrap::setUser(['id' => $user->id])` |
   | The `custom` option | `Mothtrap::setContext('name', [...])` or `Mothtrap::setExtra('key', $value)` |

5. Replace the options:

   | rollbar-php | mothtrap-php |
   |---|---|
   | `access_token` | `key`, or `MOTHTRAP_KEY` |
   | `endpoint` | `url`, or `MOTHTRAP_URL` |
   | `environment` | `environment` |
   | `code_version` | `release`, or `MOTHTRAP_RELEASE` |
   | `capture_email`, `capture_username`, `capture_ip` | `send_user_email`, `send_user_name`, `send_user_ip` |
   | `scrub_fields` | `scrub_fields` |
   | `check_ignore` | `before_send`. Return `null` to drop the event. |
   | `max_nesting_depth` | No option. The serializer stops at depth 5. |

## The browser, Vue and React: from rollbar.js

The browser SDKs send with the browser key (`mtp_`). Never put the server key (`mts_`) in the front end. If you do, Mothtrap refuses the requests and the Keys page shows a warning.

The browser key is public. Each visitor of the page can read it and copy it. The ingest limits the events of each client address that sends with a browser key (`MOTHTRAP_BROWSER_RATE_LIMIT`, 100 each minute by default).

### A Vue app with Inertia

1. Install the packages, and remove the `rollbar` package:

   ```sh
   npm install @mothtrap/browser @mothtrap/vue
   npm uninstall rollbar
   ```

2. Add the values to `.env`:

   ```dotenv
   VITE_MOTHTRAP_URL="${MOTHTRAP_URL}"
   VITE_MOTHTRAP_BROWSER_KEY=mtp_...
   VITE_MOTHTRAP_RELEASE="${MOTHTRAP_RELEASE}"
   ```

3. In `resources/js/app.js` (or `app.ts`), install the plugin in `setup` of `createInertiaApp`:

   ```js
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

   The SSR entry (`resources/js/ssr.js`) needs no change. On the SSR server, the plugin installs nothing.

4. Remove the `new Rollbar({...})` code and the Rollbar `errorHandler` of the Vue app.

### A React app

`@mothtrap/react` works with React 18 and React 19. Inertia (`@inertiajs/react`) is an option.

1. Install the packages, and remove the `rollbar` package:

   ```sh
   npm install @mothtrap/browser @mothtrap/react
   npm uninstall rollbar
   ```

2. Replace `new Rollbar({...})` with `init` from `@mothtrap/react`. Call it before the app renders. Then put the app in an `ErrorBoundary`:

   ```jsx
   import { createRoot } from 'react-dom/client'
   import { ErrorBoundary, init } from '@mothtrap/react'
   import App from './App'

   init({ url: 'https://errors.example.com', key: 'mtp_...' })

   createRoot(document.getElementById('root')).render(
     <ErrorBoundary fallback={<p>Something went wrong.</p>}>
       <App />
     </ErrorBoundary>,
   )
   ```

3. If the app uses the `ErrorBoundary` or the `Provider` of `@rollbar/react`, remove them and the `@rollbar/react` package.
4. In an Inertia app, also call `instrumentInertia(router, { user })` from `@mothtrap/react/inertia`. The README of `@mothtrap/react` gives the full `createInertiaApp` code.

The options of `init` are the options of `@mothtrap/browser`.

### A page with no framework

1. Install the package, and remove the `rollbar` package:

   ```sh
   npm install @mothtrap/browser
   npm uninstall rollbar
   ```

2. Replace `new Rollbar({...})` with `init`, before the other code of the page:

   ```js
   import * as Mothtrap from "@mothtrap/browser";

   Mothtrap.init({
     url: "https://errors.example.com",
     key: "mtp_...",
     environment: "production",
     release: "shop@2.4.0",
   });
   ```

   With no bundler, load the IIFE build with a `<script>` tag. The README of `@mothtrap/browser` gives the tag with the `integrity` attribute.

3. If the page has a Content Security Policy, add the URL of the Mothtrap instance to `connect-src`.

### The options and the calls of rollbar.js

| rollbar.js | @mothtrap/browser |
|---|---|
| `accessToken` (a `post_client_item` token) | `key`, the browser key |
| `endpoint` (`.../api/1/item/`) | `url`, the base URL of the instance |
| `captureUncaught`, `captureUnhandledRejections` | On by default (`globalHandlers: true`) |
| `environment` | `environment` |
| `payload.client.javascript.code_version` | `release` |
| `payload.person` | `setUser({ id })` |
| `ignoredMessages` | `ignoreErrors` |
| `checkIgnore`, `transform` | `beforeSend`. Return `null` to drop the event. |
| `hostSafeList`, `hostBlockList` | `allowUrls`, `denyUrls` |
| `maxItems` | `maxEventsPerPage` |
| `enabled` | `enabled` |
| `rollbar.error(error)` | `captureException(error)` |
| `rollbar.info('Text')` | `captureMessage('Text', 'info')` |

## Node.js and Python

`@mothtrap/node` replaces rollbar.js in Node.js. The Python package `mothtrap` replaces `pyrollbar`. Both send with the server key (`mts_`). The packages are not on npm or PyPI yet.

For a Node.js app:

1. Install `@mothtrap/node`.
2. Set `MOTHTRAP_URL` and `MOTHTRAP_KEY` (the server key) in the environment of the app.
3. Replace `new Rollbar({...})` with `Mothtrap.init()`.
4. In an Express app, add `Mothtrap.requestHandler()` before the routes and `Mothtrap.errorHandler()` after the routes.

For a Python app:

1. Install `mothtrap`.
2. Replace `rollbar.init(...)` with `mothtrap.init(url=..., key=...)`.
3. In a Django app, add `mothtrap.integrations.django` to `INSTALLED_APPS`. Add `mothtrap.integrations.django.MothtrapMiddleware` as the first item of `MIDDLEWARE`.

The README of each SDK has the steps for `node:http`, queue jobs, Flask, FastAPI and the other frameworks.

## Deploy and make sure that it works

1. Deploy the app.
2. Find the errors of "Before you start" in the issue list. Each error makes a new issue from the Mothtrap SDK. The event page shows `mothtrap.php.laravel` (or `mothtrap.php`) as the SDK.
3. Make sure that no event arrives from the Rollbar SDK.
4. If the app has queue jobs, make sure that a failed job shows the job class as its transaction.
5. If a problem occurs, roll back the deploy.

## Clean up, one week later

1. Remove the Rollbar package:

   ```sh
   composer remove rollbar/rollbar-laravel
   ```

   For plain PHP, remove `rollbar/rollbar`.

2. Remove the `rollbar` channel from `config/logging.php`.
3. Remove `ROLLBAR_TOKEN` and `ROLLBAR_ENDPOINT` from `.env`, `.env.example` and the deploy secrets.
4. If `bootstrap/providers.php` lists `RollbarServiceProvider::class`, remove it.

When each app of the instance uses a Mothtrap SDK, you can upgrade the server to v0.9.0. Stop the Rollbar SDKs before the upgrade. The v0.9.0 worker drops a Rollbar item that a v0.8.x server put in the spool and did not process.

## The issues after the move

The issues and the events of the Rollbar SDK stay in the dashboard. Mothtrap keeps the events until the retention period of the project ends.

The same error from a Mothtrap SDK makes a new issue. rollbar-php and the Mothtrap SDKs name the frames of a PHP trace in two forms, so the two SDKs give two fingerprints for one error. v0.9.0 removed the grouping bridge that joined these issues.

Resolve each old Rollbar issue when it gets no new events. Mothtrap does not import your old items from Rollbar.
