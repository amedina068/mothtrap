<?php

namespace App\Support\Instance;

use Illuminate\Support\Facades\Http;
use Throwable;

/**
 * Reads the health of the Rust ingest: its `/healthz` route and its spool
 * folder.
 *
 * `/healthz` answers on 127.0.0.1:8081 in the Docker image
 * (RUSTYBAR_INGEST_HEALTH_URL). The keys that the ingest adds to the answer,
 * for example the spool size or the dropped events, pass through in
 * `details`. The spool numbers come from the folder on disk, so they also
 * work when the ingest does not answer.
 */
class IngestHealth
{
    public const DEFAULT_URL = 'http://127.0.0.1:8081/healthz';

    /**
     * The migration that the Rust binary needs before it starts.
     * DoctorCommandTest compares it with EXPECTED_MIGRATION in
     * ingest/crates/ingest-db/src/schema.rs.
     */
    public const SCHEMA_MIGRATION = '2026_12_12_000200_backfill_issue_filter_pairs';

    /**
     * The name of a spool segment file. The ingest counts only these files
     * toward the spool limit (ingest/crates/rustybar-ingest/src/pipeline/spool.rs).
     */
    private const SEGMENT_FILE = '/^segment-\d+\.log$/';

    /** The spool is near its limit at this part of the limit. */
    public const SPOOL_WARN_RATIO = 0.8;

    public static function enabled(): bool
    {
        return (bool) config('rustybar.ingest.enabled', true);
    }

    public static function url(): string
    {
        return (string) (config('rustybar.ingest.health_url') ?: self::DEFAULT_URL);
    }

    /**
     * @return array{enabled: bool, url: string, reachable: bool, status: string, version: string|null, database: array<string, mixed>|null, details: array<string, mixed>, error: string|null}
     */
    public function check(): array
    {
        $result = [
            'enabled' => self::enabled(),
            'url' => self::url(),
            'reachable' => false,
            'status' => 'off',
            'version' => null,
            'database' => null,
            'details' => [],
            'error' => null,
        ];

        if (! $result['enabled']) {
            return $result;
        }

        try {
            $response = Http::connectTimeout(1)->timeout(2)->acceptJson()->get($result['url']);
        } catch (Throwable $exception) {
            return ['status' => 'unreachable', 'error' => class_basename($exception).': '.(strtok($exception->getMessage(), "\n") ?: '')] + $result;
        }

        $body = (array) $response->json();
        $status = is_string($body['status'] ?? null) ? $body['status'] : null;

        return [
            'reachable' => true,
            'status' => $response->successful() && $status === 'ok' ? 'ok' : ($status ?? 'fail'),
            'version' => is_string($body['version'] ?? null) ? $body['version'] : null,
            'database' => is_array($body['database'] ?? null) ? $body['database'] : null,
            'details' => array_diff_key($body, array_flip(['status', 'version', 'database'])),
            'error' => $response->successful() ? null : "HTTP {$response->status()}",
        ] + $result;
    }

    /**
     * The size of the spool. The ingest refuses new events with 429 when the
     * spool is larger than its limit (RUSTYBAR_SPOOL_MAX_MB). Only the
     * segment files count, as in the ingest. The cursor file and the
     * dead-letter folder do not count.
     *
     * @return array{path: string, exists: bool, writable: bool, bytes: int, files: int, limit_bytes: int, used_ratio: float}
     */
    public function spool(): array
    {
        $path = (string) config('rustybar.ingest.spool_path', '/data/spool');
        $limit = max(1, (int) config('rustybar.ingest.spool_max_mb', 512)) * 1024 * 1024;
        $exists = is_dir($path);
        [$bytes, $files] = $exists ? $this->size($path) : [0, 0];

        return [
            'path' => $path,
            'exists' => $exists,
            'writable' => $exists && is_writable($path),
            'bytes' => $bytes,
            'files' => $files,
            'limit_bytes' => $limit,
            'used_ratio' => round($bytes / $limit, 4),
        ];
    }

    /**
     * @return array{0: int, 1: int}
     */
    private function size(string $path): array
    {
        $bytes = 0;
        $files = 0;

        try {
            foreach (new \FilesystemIterator($path, \FilesystemIterator::SKIP_DOTS) as $file) {
                if ($file->isFile() && preg_match(self::SEGMENT_FILE, $file->getFilename()) === 1) {
                    $bytes += $file->getSize();
                    $files++;
                }
            }
        } catch (Throwable) {
            // A file can go away while the ingest works. The next read is correct.
        }

        return [$bytes, $files];
    }
}
