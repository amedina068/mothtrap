<?php

use App\Compat\CompatSdkLogger;
use Rollbar\Laravel\MonologHandler;

/*
 * The rollbar log channel of rollbar/rollbar-laravel. patch.php adds it to
 * config/logging.php. The case turns off the scrub fields of the SDK, so that
 * the PII check tests the scrubber of Mothtrap.
 */
return [
    'driver' => 'monolog',
    'handler' => MonologHandler::class,
    'access_token' => env('ROLLBAR_TOKEN'),
    'endpoint' => env('ROLLBAR_ENDPOINT'),
    'level' => 'debug',
    'environment' => env('COMPAT_ENVIRONMENT', 'compat'),
    'code_version' => env('COMPAT_RELEASE', 'rollbar-laravel@1.0.0'),
    'scrub_fields' => [],
    'include_exception_code_context' => true,
    'person' => ['id' => 'compat-user-1', 'email' => 'buyer@example.com'],
    'capture_email' => true,
    'verbose' => 'debug',
    'verbose_logger' => new CompatSdkLogger,
];
