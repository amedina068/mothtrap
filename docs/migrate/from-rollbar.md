# Move from Rollbar to the Mothtrap SDKs

Mothtrap v0.4.0 deprecates the Rollbar route (`POST /api/1/item/`). v1.0.0 removes it. This guide moves an app from a Rollbar SDK to a Mothtrap SDK. The issues of a rollbar-laravel or rollbar-php app stay the same issues (see [The grouping bridge](#the-grouping-bridge)).

The Mothtrap SDKs are pre-1.0 (0.2.x). Their options can change before 1.0. Each SDK needs Mothtrap v0.4.0 or later.

## Contents

- [The packages](#the-packages)
- [Before you start](#before-you-start)
- [Laravel: from rollbar-laravel](#laravel-from-rollbar-laravel)
- [Plain PHP: from rollbar-php](#plain-php-from-rollbar-php)
- [The browser and Vue: from rollbar.js](#the-browser-and-vue-from-rollbarjs)
- [Deploy and make sure that it works](#deploy-and-make-sure-that-it-works)
- [Clean up, one week later](#clean-up-one-week-later)
- [The grouping bridge](#the-grouping-bridge)
- [Keep a Rollbar SDK until v1.0.0](#keep-a-rollbar-sdk-until-v100)

## The packages

| Rollbar package | Mothtrap package | Key |
|---|---|---|
| `rollbar/rollbar-laravel` | `mothtrap/mothtrap-laravel` | Server key (`mts_`) |
| `rollbar/rollbar` (rollbar-php) | `mothtrap/mothtrap-php` | Server key (`mts_`) |
| `rollbar` (rollbar.js) in the browser | `@mothtrap/browser` | Browser key (`mtp_`) |
| `rollbar` (rollbar.js) in a Vue app | `@mothtrap/vue` and `@mothtrap/browser` | Browser key (`mtp_`) |
| `rollbar` (rollbar.js) in Node.js, `pyrollbar` | No Mothtrap SDK yet | Keep the Rollbar SDK until v1.0.0 |

The README of each SDK lists all its options:

- [mothtrap-laravel](https://github.com/amedina068/mothtrap-laravel#readme)
- [mothtrap-php](https://github.com/amedina068/mothtrap-php#readme)
- [@mothtrap/browser](https://github.com/amedina068/mothtrap-js/tree/main/browser#readme)
- [@mothtrap/vue](https://github.com/amedina068/mothtrap-js/tree/main/vue#readme)

## Before you start

1. Upgrade the Mothtrap instance to v0.4.0 or later.
2. Open the project of the app. Open the Keys page.
3. Copy the browser key (`mtp_...`).
4. Get the server key (`mts_...`). The Keys page shows a server key one time only, when it is new or after a rotate. If you do not have the server key, rotate it, then copy the new key.
5. Find two or three open issues of the app that occur each day. You use them after the deploy, to make sure that the issues did not split.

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

## The browser and Vue: from rollbar.js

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

## Deploy and make sure that it works

1. Deploy the app.
2. Open the issues of "Before you start". Make sure that they get new events. The event page shows `mothtrap.php.laravel` (or `mothtrap.php`) as the SDK. No new copy of these issues appears.
3. On the Keys page, make sure that the Rollbar token gets no new "last used" time.
4. If the app has queue jobs, make sure that a failed job shows the job class as its transaction.
5. If a problem occurs, roll back the deploy. The bridge works in both directions, so the issues do not split on a rollback either.

## Clean up, one week later

1. Remove the Rollbar package:

   ```sh
   composer remove rollbar/rollbar-laravel
   ```

   For plain PHP, remove `rollbar/rollbar`.

2. Remove the `rollbar` channel from `config/logging.php`.
3. Remove `ROLLBAR_TOKEN` and `ROLLBAR_ENDPOINT` from `.env`, `.env.example` and the deploy secrets.
4. If `bootstrap/providers.php` lists `RollbarServiceProvider::class`, remove it.
5. On the Keys page, disable the Rollbar tokens of the project.

When the project shows no legacy notice, the move of the app is complete. `docker exec mothtrap mothtrap doctor` lists each project that still sent Rollbar payloads in the last 7 days (the check `legacy_protocols`).

## The grouping bridge

rollbar-php and the Mothtrap SDKs name the frames of a PHP trace in two forms. rollbar-php names each frame with the function that its line calls. The Mothtrap SDKs name each frame with the function that holds its line. The fingerprint reads these names, so the two SDKs give two fingerprints for one error.

For each PHP event of rollbar-php or of a Mothtrap SDK, the ingest also computes the fingerprint of the other form. The worker uses it to find the issue of the other SDK:

- The first Mothtrap event of an error joins the issue of rollbar-php. The issue gets the new fingerprint.
- A later rollbar-php event of the same error finds the issue in the other direction. Examples are an old server in a rolling deploy and a queue worker that did not restart.
- No fingerprint of an existing issue changes before a new event joins it. No data migration runs.

`docs/event-model.md`, "Migration bridge", gives the full rule. `docs/ingest-v1.md`, section 14, gives the protocol rule.

### The known gaps of the bridge

- The bridge is for PHP events only. rollbar.js and `@mothtrap/browser` name the frames in the same form, so a JavaScript event gets no bridge. A browser error can start a new issue after the move, for example when the file names of the frames differ. Resolve the old rollbar.js issues when they get no new events.
- An event with a custom `fingerprint` gets no bridge. The SDK sends the same strings in both forms, so the issue stays.
- The move of the names is correct only when the oldest frame of each trace has no function. A PHP trace starts at the `{main}` script, which has no function. If the worker cut the frames of a long trace (more than 250 frames), the bridge hash can differ.
- A rollbar-php message event cannot compute the template hash. After a Mothtrap message event joins the issue, a rollbar-php event of the same message makes a new issue.
- The bridge reads the closure names as `{closure}`. It does not find an issue of v0.3.3 with the PHP 8.4 closure names of rollbar-php.
- v1.0.0 removes the Rollbar route and the direction "rollbar-php to Mothtrap". The direction "Mothtrap to rollbar-php" stays until v1.1.0.

## Keep a Rollbar SDK until v1.0.0

Until v1.0.0, Mothtrap accepts the Rollbar item API (`POST /api/1/item/` with `X-Rollbar-Access-Token`). Use it only for an app that you did not move yet. A new project has no Rollbar token. The section "Legacy keys" of the Keys page can add one.

1. In your app, set the access token to the Mothtrap token.
2. Set the endpoint of the SDK to your Mothtrap server:
   - `rollbar/rollbar` and `rollbar/rollbar-laravel`: `endpoint` is `https://<your Mothtrap host>/api/1/`. The SDK adds `item/`. In Laravel, keep the value in `.env` (`ROLLBAR_ENDPOINT`) and write `'endpoint' => env('ROLLBAR_ENDPOINT')` in the `rollbar` channel of `config/logging.php`.
   - `pyrollbar`: `endpoint` is `https://<your Mothtrap host>/api/1/`.
   - `rollbar.js` in the browser and in Node: `endpoint` is `https://<your Mothtrap host>/api/1/item/`.
3. In Laravel, the `rollbar` channel must be in the `channels` list of the `stack` channel in `config/logging.php`. `LOG_STACK=single,rollbar` in `.env` does this only when the `stack` channel reads `LOG_STACK`. If your `stack` channel has a fixed list, add `'rollbar'` to that list. Without it, Laravel sends no error to Mothtrap.
4. To see the user of each error, set `person_fn`. For example, rollbar-laravel takes `'person_fn' => 'Auth::user'` in the `rollbar` channel.
5. To see releases, set `code_version`, for example `'code_version' => env('APP_VERSION')`. Set `APP_VERSION` on each deploy.
6. In a browser, use a token with the `post_client_item` scope, because each visitor can read it.

Mothtrap drops a repeated item `uuid`, like Rollbar. Mothtrap does not import your old Rollbar items.
