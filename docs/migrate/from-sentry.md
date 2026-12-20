# Move from Sentry to the Mothtrap SDKs

Mothtrap v0.4.0 deprecates the Sentry routes (`POST /api/<project id>/envelope/` and `POST /api/<project id>/store/`). v1.0.0 removes them. This guide moves an app from a Sentry SDK to a Mothtrap SDK. It gives the Sentry option names and the Mothtrap option names side by side.

The Mothtrap SDKs are pre-1.0 (0.2.x). Their options can change before 1.0. Each SDK needs Mothtrap v0.4.0 or later.

## Contents

- [The packages](#the-packages)
- [Before you start](#before-you-start)
- [Laravel: from sentry-laravel](#laravel-from-sentry-laravel)
- [Plain PHP: from sentry-php](#plain-php-from-sentry-php)
- [The browser: from @sentry/browser](#the-browser-from-sentrybrowser)
- [Vue: from @sentry/vue](#vue-from-sentryvue)
- [Deploy and make sure that it works](#deploy-and-make-sure-that-it-works)
- [Clean up, one week later](#clean-up-one-week-later)
- [The issues after the move](#the-issues-after-the-move)
- [Keep a Sentry SDK until v1.0.0](#keep-a-sentry-sdk-until-v100)

## The packages

| Sentry package | Mothtrap package | Key |
|---|---|---|
| `sentry/sentry-laravel` | `mothtrap/mothtrap-laravel` | Server key (`mts_`) |
| `sentry/sentry` (sentry-php) | `mothtrap/mothtrap-php` | Server key (`mts_`) |
| `@sentry/browser` | `@mothtrap/browser` | Browser key (`mtp_`) |
| `@sentry/vue` | `@mothtrap/vue` and `@mothtrap/browser` | Browser key (`mtp_`) |
| `@sentry/react`, `@sentry/node`, `sentry-sdk` (Python) | No Mothtrap SDK yet | Keep the Sentry SDK until v1.0.0 |

The README of each SDK lists all its options:

- [mothtrap-laravel](https://github.com/amedina068/mothtrap-laravel#readme)
- [mothtrap-php](https://github.com/amedina068/mothtrap-php#readme)
- [@mothtrap/browser](https://github.com/amedina068/mothtrap-js/tree/main/browser#readme)
- [@mothtrap/vue](https://github.com/amedina068/mothtrap-js/tree/main/vue#readme)

A Sentry SDK has one DSN for the back end and the front end. Mothtrap has two keys. The server key (`mts_`) is a secret for the back end. The browser key (`mtp_`) is public and goes into the front end.

## Before you start

1. Upgrade the Mothtrap instance to v0.4.0 or later.
2. Open the project of the app. Open the Keys page.
3. Copy the browser key (`mtp_...`).
4. Get the server key (`mts_...`). The Keys page shows a server key one time only, when it is new or after a rotate. If you do not have the server key, rotate it, then copy the new key.
5. Find two or three open issues of the app that occur each day. You use them after the deploy.

A project from before v0.4.0 got its server key from a migration, and nobody saw that key. Rotate the server key of such a project before you use it.

## Laravel: from sentry-laravel

1. Install the package:

   ```sh
   composer require mothtrap/mothtrap-laravel
   ```

   Laravel finds the service provider and the `Mothtrap` facade.

2. Add the values to `.env` and to the secrets of the deploy:

   ```dotenv
   MOTHTRAP_URL=https://errors.example.com
   MOTHTRAP_KEY=mts_...
   ```

3. In `bootstrap/app.php`, remove `Integration::handles($exceptions);` and its `use Sentry\Laravel\Integration;` line. The Mothtrap package registers itself with the exception handler of Laravel.

4. In `config/logging.php`, add the `mothtrap` channel, and put it in place of the `sentry` channel in the `stack` channel:

   ```php
   'mothtrap' => [
       'driver' => 'mothtrap',
       'level' => 'warning',
   ],
   ```

   The log channel skips an exception that the handler already sent, so one error makes one event.

5. Set the release in the deploy script, before `config:cache`:

   ```sh
   export MOTHTRAP_RELEASE="$(git rev-parse --short HEAD)"
   ```

6. Replace `php artisan sentry:test` with the test of Mothtrap:

   ```sh
   php artisan mothtrap:test
   ```

The environment variables:

| sentry-laravel | mothtrap-laravel |
|---|---|
| `SENTRY_LARAVEL_DSN` | `MOTHTRAP_URL` and `MOTHTRAP_KEY` |
| `SENTRY_ENVIRONMENT` | `MOTHTRAP_ENVIRONMENT`. The default is `APP_ENV`. |
| `SENTRY_RELEASE` | `MOTHTRAP_RELEASE`. The default is the commit of `.git/HEAD`. |
| `SENTRY_SAMPLE_RATE` | `MOTHTRAP_SAMPLE_RATE` |
| `SENTRY_SEND_DEFAULT_PII` | `MOTHTRAP_SEND_USER_EMAIL`, `MOTHTRAP_SEND_USER_NAME` and `MOTHTRAP_SEND_USER_IP`, one for each field |
| `SENTRY_TRACES_SAMPLE_RATE`, `SENTRY_PROFILES_SAMPLE_RATE` | None. Mothtrap keeps no performance data. |

The breadcrumbs of `config/sentry.php` and of `config/mothtrap.php`:

| sentry-laravel `breadcrumbs` | mothtrap-laravel `breadcrumbs` |
|---|---|
| `logs` | `logs` |
| `cache` | `cache` |
| `sql_queries` | `queries` (off by default) |
| `sql_bindings` | `query_bindings` (off by default) |
| `queue_info` | `queue` |
| `command_info` | `commands` |
| `http_client_requests` | `http_client` |

To publish `config/mothtrap.php`, run `php artisan vendor:publish --tag=mothtrap-config`. In your code, replace `\Sentry\captureException($e)` with `Mothtrap::captureException($e)` (the facade `Mothtrap\Laravel\Facades\Mothtrap`).

## Plain PHP: from sentry-php

1. Install the package:

   ```sh
   composer require mothtrap/mothtrap-php
   ```

2. Set the URL and the server key in the environment:

   ```dotenv
   MOTHTRAP_URL=https://errors.example.com
   MOTHTRAP_KEY=mts_...
   ```

3. Replace `\Sentry\init([...])` with `Mothtrap::init([...])`, as early as possible in the app:

   ```php
   require __DIR__.'/../vendor/autoload.php';

   Mothtrap\Mothtrap::init([
       'environment' => 'production',
   ]);
   ```

The options:

| sentry-php | mothtrap-php |
|---|---|
| `dsn` | `url` and `key`, or `MOTHTRAP_URL` and `MOTHTRAP_KEY` |
| `environment` | `environment` |
| `release` | `release` |
| `server_name` | `server_name` |
| `sample_rate` | `sample_rate` |
| `before_send` (gets an `Event` object) | `before_send` (gets the event as an array, and the exception) |
| `before_breadcrumb` | `before_breadcrumb` (gets the breadcrumb as an array) |
| `ignore_exceptions` | `ignore_exceptions` |
| `max_breadcrumbs` | `max_breadcrumbs` (0 to 100) |
| `send_default_pii` | `send_user_email`, `send_user_name` and `send_user_ip` |
| `in_app_include`, `in_app_exclude` | `in_app_include`, `in_app_exclude` |
| `context_lines` | `context_lines` (0 to 5) |
| `error_types` | `error_types` |
| `attach_stacktrace` | `attach_stacktrace` |
| `max_request_body_size` | `request_body` (`never`, `small` or `always`) |
| `http_timeout`, `http_connect_timeout` | `timeout`, `connect_timeout` |
| `traces_sample_rate`, `profiles_sample_rate` | None |

The functions:

| sentry-php | mothtrap-php |
|---|---|
| `\Sentry\captureException($e)` | `Mothtrap::captureException($e)` |
| `\Sentry\captureMessage('Text', Severity::warning())` | `Mothtrap::captureMessage('Text', Level::Warning)` |
| `\Sentry\addBreadcrumb(...)` | `Mothtrap::addBreadcrumb(...)` |
| `\Sentry\configureScope(...)` | `Mothtrap::configureScope(...)` |
| `\Sentry\withScope(...)` | `Mothtrap::withScope(...)` |

## The browser: from @sentry/browser

The browser SDKs send with the browser key (`mtp_`). Never put the server key (`mts_`) in the front end. If you do, Mothtrap refuses the requests and the Keys page shows a warning.

The browser key is public. Each visitor of the page can read it and copy it. The ingest limits the events of each client address that sends with a browser key (`MOTHTRAP_BROWSER_RATE_LIMIT`, 100 each minute by default).

1. Install the package, and remove the Sentry package:

   ```sh
   npm install @mothtrap/browser
   npm uninstall @sentry/browser
   ```

2. Replace `Sentry.init({...})` with `init`, before the other code of the page:

   ```js
   import * as Mothtrap from "@mothtrap/browser";

   Mothtrap.init({
     url: "https://errors.example.com",
     key: "mtp_...",
     environment: "production",
     release: "shop@2.4.0",
   });
   ```

3. Replace each `Sentry.` call with the `Mothtrap.` call of the same name. For example, `Sentry.captureException(error)` becomes `Mothtrap.captureException(error)`.

4. If the page has a Content Security Policy, add the URL of the Mothtrap instance to `connect-src`.

The options:

| @sentry/browser | @mothtrap/browser |
|---|---|
| `dsn` | `url` and `key` (the browser key) |
| `environment`, `release`, `dist` | `environment`, `release`, `dist` |
| `sampleRate` | `sampleRate` |
| `beforeSend`, `beforeBreadcrumb` | `beforeSend`, `beforeBreadcrumb` |
| `ignoreErrors` | `ignoreErrors` |
| `allowUrls`, `denyUrls` | `allowUrls`, `denyUrls` |
| `maxBreadcrumbs` | `maxBreadcrumbs` (100 at most) |
| `sendDefaultPii` | `sendUserEmail`, `sendUserName` and `sendUserIp` |
| `enabled` | `enabled` |
| `integrations`, `tracesSampleRate`, `replaysSessionSampleRate` | None. The SDK has its own breadcrumbs. Mothtrap keeps no traces and no replays. |

The functions `captureException`, `captureMessage`, `addBreadcrumb`, `setUser`, `setTag`, `setTags`, `setContext`, `setExtra`, `flush` and `close` have the same names.

From v0.6.0, Mothtrap applies the source maps that a CI job uploads. Without the maps, a minified stack trace stays minified. The README section "Upload source maps" gives the steps.

## Vue: from @sentry/vue

1. Install the packages, and remove the Sentry package:

   ```sh
   npm install @mothtrap/browser @mothtrap/vue
   npm uninstall @sentry/vue
   ```

2. Replace `Sentry.init({ app, dsn })` with the plugin. Call `app.use` before `app.mount`:

   ```js
   import { createApp } from 'vue'
   import { createMothtrap } from '@mothtrap/vue'
   import App from './App.vue'

   const app = createApp(App)
   app.use(createMothtrap({ url: 'https://errors.example.com', key: 'mtp_...' }))
   app.mount('#app')
   ```

3. In an Inertia app, also call `instrumentInertia(router, { user })` from `@mothtrap/vue/inertia`. The README of `@mothtrap/vue` gives the full `createInertiaApp` code. [Move from Rollbar](from-rollbar.md#a-vue-app-with-inertia) has the same code.

The options of `@mothtrap/vue` are the options of `@mothtrap/browser`, plus these:

| @sentry/vue | @mothtrap/vue |
|---|---|
| `app` | No option. `app.use(createMothtrap(...))` gives the app. |
| `attachProps` | `attachProps`. The default is `false`. |
| `logErrors` | `logErrors` |
| `browserTracingIntegration` with the Vue router | None. With Inertia, `instrumentInertia` adds a navigation breadcrumb and sets the transaction. |

## Deploy and make sure that it works

1. Deploy the app.
2. Send a test. In Laravel, run `php artisan mothtrap:test`. The test issue must be there.
3. Open the issues of "Before you start". Make sure that they get new events. The event page shows `mothtrap.php.laravel` (or `mothtrap.php`, `mothtrap.javascript.vue`) as the SDK.
4. On the Keys page, make sure that the Sentry key gets no new "last used" time.

## Clean up, one week later

1. Remove the Sentry packages, for example:

   ```sh
   composer remove sentry/sentry-laravel
   npm uninstall @sentry/browser @sentry/vue
   ```

2. Remove `config/sentry.php` and the `sentry` log channel.
3. Remove `SENTRY_LARAVEL_DSN` (or `SENTRY_DSN`) from `.env`, `.env.example` and the deploy secrets.
4. On the Keys page, disable the Sentry key of the project.

When the project shows no legacy notice, the move of the app is complete. `docker exec mothtrap mothtrap doctor` lists each project that still sent Sentry payloads in the last 7 days (the check `legacy_protocols`).

## The issues after the move

The grouping bridge of Mothtrap is for rollbar-php only (`docs/event-model.md`, "Migration bridge"). A Sentry event gets no bridge:

- sentry-php names the frames of a PHP trace as the Mothtrap SDKs do. Thus a PHP error usually keeps its issue. If the in-app rules of the two SDKs differ, the error can start a new issue. Use the same `in_app_include` and `in_app_exclude` values to keep the in-app frames the same.
- An event with a custom `fingerprint` keeps its issue when the app sends the same strings.
- A browser error can start a new issue after the move, for example when the file names of the frames differ.

If a new issue starts, resolve the old Sentry issue when it gets no new events.

## Keep a Sentry SDK until v1.0.0

Until v1.0.0, Mothtrap accepts the Sentry routes. Use them only for an app that you did not move yet. A new project has no Sentry key. The section "Legacy keys" of the Keys page can add one.

1. Copy the DSN of the project from the Keys page.
2. Replace the Sentry DSN of your app with the Mothtrap DSN. Most SDKs read it from `SENTRY_DSN`. The Laravel SDK reads `SENTRY_LARAVEL_DSN`.
3. Deploy the app. Then send an error, for example with `php artisan sentry:test`.

Mothtrap drops the performance data. To save bandwidth, set `traces_sample_rate` (or `tracesSampleRate`) to `0`. Mothtrap does not import your old Sentry events.
