<?php

/**
 * The shared code of the php-rollbar case: the exception, the function that
 * throws it, a logger that shows the errors of the SDK, and the SDK config.
 */

use Psr\Log\AbstractLogger;
use Psr\Log\LogLevel;

final class CompatCheckoutException extends RuntimeException {}

final class CompatBurstException extends RuntimeException {}

function compat_checkout(): void
{
    throw new CompatCheckoutException('compat rollbar-php checkout failed');
}

/**
 * Writes each error of the SDK to stderr. A warning of the SDK is not a
 * transport error, so the logger skips it. The orchestrator reads the lines
 * that start with SDK-ERROR.
 */
final class CompatSdkLogger extends AbstractLogger
{
    public function __construct(private readonly string $prefix = 'SDK-ERROR') {}

    public function log($level, string|Stringable $message, array $context = []): void
    {
        if (! in_array($level, [LogLevel::ERROR, LogLevel::CRITICAL, LogLevel::ALERT, LogLevel::EMERGENCY], true)) {
            return;
        }
        file_put_contents('php://stderr', "{$this->prefix}: [{$level}] ".substr((string) $message, 0, 400)."\n");
    }
}

/**
 * The case turns off the scrub fields of the SDK, so that the PII check
 * tests the scrubber of Mothtrap. It turns on the code context, so that the
 * frames have source lines.
 */
function compat_rollbar_config(string $token, string $endpoint, string $prefix = 'SDK-ERROR'): array
{
    return [
        'access_token' => $token,
        'endpoint' => $endpoint,
        'environment' => getenv('COMPAT_ENVIRONMENT') ?: 'compat',
        'code_version' => getenv('COMPAT_RELEASE') ?: 'php-rollbar@1.0.0',
        'root' => dirname(__DIR__),
        'scrub_fields' => [],
        'include_exception_code_context' => true,
        'person' => ['id' => 'compat-user-1', 'email' => 'buyer@example.com'],
        'capture_email' => true,
        'verbose' => LogLevel::DEBUG,
        'verbose_logger' => new CompatSdkLogger($prefix),
    ];
}
