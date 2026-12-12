<?php

// The ingest that `composer dev:ingest` starts runs in the project folder.
// `php artisan serve` runs PHP in public/. Thus a relative spool folder
// starts at the project folder for both.
$spool = (string) env('RUSTYBAR_SPOOL_DIR', '/data/spool');

return [

    /*
    |--------------------------------------------------------------------------
    | The Rust ingest
    |--------------------------------------------------------------------------
    |
    | The Docker image runs rustybar-ingest on 127.0.0.1:8081 and sets
    | RUSTYBAR_INGEST_HEALTH_URL. Then /up also fails when the ingest does not
    | answer. Set RUSTYBAR_INGEST=false when another container runs the ingest.
    |
    */

    'ingest' => [
        'enabled' => (bool) env('RUSTYBAR_INGEST', true),
        'health_url' => env('RUSTYBAR_INGEST_HEALTH_URL'),

        // The spool of the ingest. rustybar:doctor and get-ingest-health read
        // its size. The ingest answers 429 when the spool is larger than the
        // limit. The ingest reads the same variables, with the same defaults.
        'spool_path' => $spool === '' || str_starts_with($spool, '/') ? $spool : base_path($spool),
        'spool_max_mb' => (int) env('RUSTYBAR_SPOOL_MAX_MB', 512),
    ],

    /*
    |--------------------------------------------------------------------------
    | The REST API
    |--------------------------------------------------------------------------
    |
    | The requests that each user can send to /api/v1 in one minute.
    |
    */

    'api' => [
        'rate_limit' => (int) env('RUSTYBAR_API_RATE_LIMIT', 300),
    ],

    /*
    |--------------------------------------------------------------------------
    | Webhook channels
    |--------------------------------------------------------------------------
    |
    | A Slack, Discord or webhook channel must point to a public address. Set
    | RUSTYBAR_ALLOW_PRIVATE_WEBHOOKS=true to also send to the private
    | networks (10/8, 172.16/12, 192.168/16, 100.64/10 and fc00::/7).
    | Loopback, link-local and the metadata addresses stay blocked.
    |
    */

    'webhooks' => [
        'allow_private' => (bool) env('RUSTYBAR_ALLOW_PRIVATE_WEBHOOKS', false),
    ],

    /*
    |--------------------------------------------------------------------------
    | Proxies and hosts
    |--------------------------------------------------------------------------
    |
    | The app always trusts the X-Forwarded-* headers from 127.0.0.1 and ::1,
    | the address of the bundled Caddy. TRUSTED_PROXIES adds the addresses of
    | another proxy, for example 172.17.0.1 for a proxy on the Docker host.
    |
    | The app answers for the host of APP_URL and the loopback names.
    | TRUSTED_HOSTS adds other host names. The links in emails always use
    | APP_URL.
    |
    */

    'trusted_proxies' => array_values(array_filter(array_map('trim', explode(',', (string) env('TRUSTED_PROXIES', ''))))),

    'trusted_hosts' => array_values(array_filter(array_map('trim', explode(',', (string) env('TRUSTED_HOSTS', ''))))),

    /*
    |--------------------------------------------------------------------------
    | The setup token
    |--------------------------------------------------------------------------
    |
    | The setup token is an HMAC of APP_KEY and the random nonce in this file.
    | `rustybar:setup-url --rotate` writes a new nonce. The Docker image runs
    | it on each start, so a setup URL from an old log stops working. In the
    | image, the file is next to the app key in /data/.secrets.
    |
    */

    'setup' => [
        'nonce_file' => env('RUSTYBAR_SETUP_NONCE_FILE', env('APP_KEY_FILE')
            ? dirname((string) env('APP_KEY_FILE')).'/setup_nonce'
            : storage_path('app/private/setup_nonce')),
    ],

];
