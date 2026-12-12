<?php

namespace App\Support\Instance;

use App\Alerts\Senders\EmailSender;
use App\Models\IssueSignal;
use App\Models\User;
use Closure;
use Illuminate\Contracts\Console\Kernel;
use Illuminate\Support\Str;
use Symfony\Component\Console\Input\ArrayInput;
use Symfony\Component\Console\Output\NullOutput;
use Throwable;

/**
 * The health checks of `rustybar:doctor` and of the `run-doctor` tool.
 *
 * Each check returns `{id, status, message, fix}` (`DoctorCheck`).
 *
 * `--fix` runs only the fixes in `SAFE_FIXES`. Each one creates a folder or a
 * link that is missing, and none of them changes data. The doctor never runs
 * migrations and never changes the environment.
 *
 * @phpstan-type DoctorResult array{id: string, status: string, message: string, fix: string}
 */
class InstanceDoctor
{
    /** The checks that `--fix` can repair. */
    public const SAFE_FIXES = ['storage_link', 'spool'];

    /** A signal that waits longer than this has no dispatcher. */
    public const SIGNAL_STALE_MINUTES = 5;

    public function __construct(
        private InstanceStatus $status,
        private IngestHealth $ingest,
        private Kernel $artisan,
    ) {}

    /**
     * @return list<array{id: string, status: string, message: string, fix: string, fixed?: bool}>
     */
    public function run(bool $fix = false): array
    {
        $checks = [];

        foreach ($this->checks() as $id => $check) {
            $result = $check();

            if ($fix && $result['status'] !== DoctorCheck::OK && in_array($id, self::SAFE_FIXES, true)) {
                $this->repair($id);
                $result = $check();
                $result['fixed'] = $result['status'] === DoctorCheck::OK;
            }

            $checks[] = $result;
        }

        return $checks;
    }

    /**
     * @param  list<array{status: string}>  $checks
     * @return array{ok: int, warn: int, fail: int}
     */
    public static function summary(array $checks): array
    {
        $count = fn (string $status): int => count(array_filter($checks, fn (array $check): bool => $check['status'] === $status));

        return ['ok' => $count(DoctorCheck::OK), 'warn' => $count(DoctorCheck::WARN), 'fail' => $count(DoctorCheck::FAIL)];
    }

    /**
     * @return array<string, Closure(): array{id: string, status: string, message: string, fix: string}>
     */
    private function checks(): array
    {
        return [
            'app_key' => fn () => $this->appKey(),
            'database' => fn () => $this->database(),
            'migrations' => fn () => $this->migrations(),
            'schema_marker' => fn () => $this->schemaMarker(),
            'storage_writable' => fn () => $this->storageWritable(),
            'storage_link' => fn () => $this->storageLink(),
            'ingest' => fn () => $this->ingestAnswers(),
            'spool' => fn () => $this->spool(),
            'queue_heartbeat' => fn () => $this->queueHeartbeat(),
            'scheduler_heartbeat' => fn () => $this->schedulerHeartbeat(),
            'alert_dispatcher' => fn () => $this->alertDispatcher(),
            'cache_store' => fn () => $this->cacheStore(),
            'mail' => fn () => $this->mail(),
            'owner' => fn () => $this->owner(),
            'app_env' => fn () => $this->appEnv(),
            'app_debug' => fn () => $this->appDebug(),
            'sqlite_php' => fn () => $this->sqlitePhp(),
        ];
    }

    /** @return DoctorResult */
    private function appKey(): array
    {
        return config('app.key')
            ? DoctorCheck::ok('app_key', 'APP_KEY is set.')
            : DoctorCheck::fail('app_key', 'APP_KEY is empty. Sessions, the setup token and the notification settings do not work.', 'Set APP_KEY in the environment. In the Docker image, the key is in /data/.secrets/app_key.');
    }

    /** @return DoctorResult */
    private function database(): array
    {
        $database = $this->status->database();

        return $database['connected']
            ? DoctorCheck::ok('database', "The {$database['driver']} database answers.")
            : DoctorCheck::fail('database', "The {$database['driver']} database does not answer: {$database['error']}", 'Make sure that the DB_* variables are correct and that the database server runs.');
    }

    /** @return DoctorResult */
    private function migrations(): array
    {
        $pending = $this->status->pendingMigrations();

        return match (true) {
            $pending === null => DoctorCheck::fail('migrations', 'The migration state cannot be read.', 'Correct the database check first.'),
            $pending === 0 => DoctorCheck::ok('migrations', 'All migrations ran.'),
            default => DoctorCheck::warn('migrations', "{$pending} migrations did not run.", 'Run php artisan migrate --force. The doctor does not run migrations.'),
        };
    }

    /** @return DoctorResult */
    private function schemaMarker(): array
    {
        $ran = $this->status->schemaMarkerRan();
        $name = IngestHealth::SCHEMA_MIGRATION;

        return match ($ran) {
            true => DoctorCheck::ok('schema_marker', "The ingest schema migration {$name} ran."),
            false => DoctorCheck::fail('schema_marker', "The ingest schema migration {$name} did not run. The Rust ingest does not start without it.", 'Run php artisan migrate --force. Then restart the ingest.'),
            default => DoctorCheck::fail('schema_marker', 'The migrations table cannot be read.', 'Correct the database check first.'),
        };
    }

    /** @return DoctorResult */
    private function storageWritable(): array
    {
        $paths = [storage_path('app'), storage_path('framework/cache'), storage_path('framework/views'), storage_path('logs')];
        $blocked = array_values(array_filter($paths, fn (string $path): bool => ! is_dir($path) || ! is_writable($path)));

        return $blocked === []
            ? DoctorCheck::ok('storage_writable', 'The storage folders are writable.')
            : DoctorCheck::fail('storage_writable', 'These folders are missing or not writable: '.implode(', ', $blocked).'.', 'Give the web server user write access to the storage folder.');
    }

    /** @return DoctorResult */
    private function storageLink(): array
    {
        return file_exists(public_path('storage'))
            ? DoctorCheck::ok('storage_link', 'public/storage links to the storage folder.')
            : DoctorCheck::warn('storage_link', 'public/storage does not exist. Uploaded files do not load.', 'Run php artisan rustybar:doctor --fix, or run php artisan storage:link.');
    }

    /** @return DoctorResult */
    private function ingestAnswers(): array
    {
        $health = $this->ingest->check();

        if (! $health['enabled']) {
            return DoctorCheck::ok('ingest', 'The ingest of this container is off (RUSTYBAR_INGEST=false). Another container runs it.');
        }

        if (! $health['reachable']) {
            return DoctorCheck::fail('ingest', "The ingest does not answer at {$health['url']}: {$health['error']}. The SDKs cannot send events.", 'Start the ingest. In the Docker image, s6 runs rustybar-ingest: read docker logs for its error. Outside Docker, run the rustybar-ingest binary or set RUSTYBAR_INGEST_HEALTH_URL.');
        }

        if ($health['status'] !== 'ok') {
            return DoctorCheck::fail('ingest', "The ingest answers at {$health['url']}, but it is not healthy ({$health['status']}). The database check of the ingest failed.", 'Make sure that the ingest uses the same DB_* variables as Laravel. Read the log of the ingest.');
        }

        return DoctorCheck::ok('ingest', "The ingest answers at {$health['url']}".($health['version'] ? " (version {$health['version']})." : '.'));
    }

    /** @return DoctorResult */
    private function spool(): array
    {
        if (! IngestHealth::enabled()) {
            return DoctorCheck::ok('spool', 'The ingest of this container is off. The other container owns the spool.');
        }

        $spool = $this->ingest->spool();
        $used = (int) round($spool['used_ratio'] * 100);

        return match (true) {
            ! $spool['exists'] => DoctorCheck::warn('spool', "The spool folder {$spool['path']} does not exist.", 'Run php artisan rustybar:doctor --fix, or set RUSTYBAR_SPOOL_DIR to the spool folder of the ingest.'),
            ! $spool['writable'] => DoctorCheck::fail('spool', "The spool folder {$spool['path']} is not writable. The ingest cannot accept events.", 'Give the user of the ingest write access to the spool folder.'),
            $spool['bytes'] >= $spool['limit_bytes'] => DoctorCheck::fail('spool', "The spool holds {$spool['bytes']} bytes, the limit is {$spool['limit_bytes']}. The ingest refuses new events with 429.", 'Make sure that the database answers, so that the ingest worker can empty the spool. Or set a larger RUSTYBAR_SPOOL_MAX_MB.'),
            $spool['used_ratio'] >= IngestHealth::SPOOL_WARN_RATIO => DoctorCheck::warn('spool', "The spool is {$used}% full ({$spool['bytes']} of {$spool['limit_bytes']} bytes).", 'Make sure that the database is fast enough for the event rate. Read get-ingest-health for the events each minute.'),
            default => DoctorCheck::ok('spool', "The spool is writable and {$used}% full."),
        };
    }

    /** @return DoctorResult */
    private function queueHeartbeat(): array
    {
        $connection = (string) config('queue.default');

        if (InstanceStatus::worker($connection) === 'none') {
            return DoctorCheck::ok('queue_heartbeat', "The queue is {$connection}. Each job runs inside its request, so no worker is necessary.");
        }

        $beat = Heartbeats::last(Heartbeats::QUEUE);

        if (Heartbeats::isFresh($beat)) {
            return DoctorCheck::ok('queue_heartbeat', 'A queue worker ran a job at '.$beat->toIso8601String().'.');
        }

        return DoctorCheck::warn(
            'queue_heartbeat',
            $beat ? 'The last queue heartbeat is from '.$beat->toIso8601String().'. No worker took a job since then.' : 'No queue worker ran the heartbeat job yet. Emails and webhooks wait in the queue.',
            'Start the worker: php artisan queue:work. The scheduler must also run, because it sends the heartbeat job.',
        );
    }

    /** @return DoctorResult */
    private function schedulerHeartbeat(): array
    {
        $beat = Heartbeats::last(Heartbeats::SCHEDULER);

        if (Heartbeats::isFresh($beat)) {
            return DoctorCheck::ok('scheduler_heartbeat', 'The scheduler ran at '.$beat->toIso8601String().'.');
        }

        return DoctorCheck::warn(
            'scheduler_heartbeat',
            $beat ? 'The scheduler last ran at '.$beat->toIso8601String().'.' : 'The scheduler did not run yet. The retention job does not delete old events.',
            'Run php artisan schedule:work, or add a cron entry for php artisan schedule:run each minute.',
        );
    }

    /** @return DoctorResult */
    private function alertDispatcher(): array
    {
        try {
            $waiting = IssueSignal::query()
                ->whereNull('processed_at')
                ->where('created_at', '<', now()->subMinutes(self::SIGNAL_STALE_MINUTES))
                ->count();
        } catch (Throwable) {
            return DoctorCheck::warn('alert_dispatcher', 'The alert signals cannot be read.', 'Correct the database and migrations checks first.');
        }

        if ($waiting === 0) {
            return DoctorCheck::ok('alert_dispatcher', 'No alert signal waits longer than '.self::SIGNAL_STALE_MINUTES.' minutes.');
        }

        return DoctorCheck::warn(
            'alert_dispatcher',
            $waiting.' '.Str::plural('alert signal', $waiting).' waited longer than '.self::SIGNAL_STALE_MINUTES.' minutes. The alert dispatcher does not run, so no alert goes out.',
            'In the Docker image, the s6 service rustybar-alerts runs the dispatcher: read docker logs, and make sure that RUSTYBAR_ALERTS is not false. Outside Docker, run php artisan rustybar:alerts:dispatch --loop as a service.',
        );
    }

    /** @return DoctorResult */
    private function cacheStore(): array
    {
        return config('cache.default') === 'array'
            ? DoctorCheck::warn('cache_store', 'The cache store is array. Locks, rate limits, heartbeats and login links do not last between requests.', 'Set CACHE_STORE to database, file or redis.')
            : DoctorCheck::ok('cache_store', 'The cache store is '.config('cache.default').'.');
    }

    /**
     * The same health text as the banner of the channels page.
     *
     * @return DoctorResult
     */
    private function mail(): array
    {
        $health = app(EmailSender::class)->health();

        return $health !== null
            ? DoctorCheck::warn('mail', "{$health} Invitations and password reset emails also do not leave this server. Slack, Discord and webhook alerts work.", 'Set MAIL_MAILER=smtp with MAIL_HOST, MAIL_PORT, MAIL_USERNAME, MAIL_PASSWORD and MAIL_FROM_ADDRESS. Then call send-test-email.')
            : DoctorCheck::ok('mail', 'The mailer is '.config('mail.default').'.');
    }

    /** @return DoctorResult */
    private function owner(): array
    {
        if (! $this->status->database()['connected']) {
            return DoctorCheck::fail('owner', 'The owner cannot be read, because the database does not answer.', 'Correct the database check first.');
        }

        return User::query()->where('is_owner', true)->exists()
            ? DoctorCheck::ok('owner', 'An owner account exists.')
            : DoctorCheck::warn('owner', 'This instance has no owner yet.', 'Run php artisan rustybar:install --name="Your Name" --email=you@example.com --json, or open the setup URL.');
    }

    /** @return DoctorResult */
    private function appEnv(): array
    {
        $environment = (string) app()->environment();

        return $environment === 'production'
            ? DoctorCheck::ok('app_env', 'APP_ENV is production.')
            : DoctorCheck::warn('app_env', "APP_ENV is {$environment}, not production. Laravel then uses the settings for development, for example in the logs and the error pages.", 'Set APP_ENV=production in the environment of this instance.');
    }

    /** @return DoctorResult */
    private function appDebug(): array
    {
        return config('app.debug')
            ? DoctorCheck::warn('app_debug', 'APP_DEBUG is true. An error page then shows the code, the environment variables and the secrets of this instance to each visitor.', 'Set APP_DEBUG=false in the environment of this instance.')
            : DoctorCheck::ok('app_debug', 'APP_DEBUG is false.');
    }

    /**
     * Laravel starts an SQLite transaction with the `transaction_mode` of the
     * connection (IMMEDIATE) only on PHP 8.4 or later. On an older PHP, the
     * transaction is DEFERRED.
     *
     * @return DoctorResult
     */
    private function sqlitePhp(): array
    {
        if ($this->databaseDriver() !== 'sqlite') {
            return DoctorCheck::ok('sqlite_php', 'The database is not SQLite.');
        }

        $php = $this->phpVersion();

        return version_compare($php, '8.4.0', '>=')
            ? DoctorCheck::ok('sqlite_php', "PHP {$php} starts SQLite transactions in the IMMEDIATE mode.")
            : DoctorCheck::warn('sqlite_php', "PHP {$php} starts SQLite transactions in the DEFERRED mode, not IMMEDIATE. A write can then fail with \"database is locked\" when the ingest writes at the same time.", 'Use PHP 8.4 or later. The Docker image has PHP 8.4. For a high event rate, use PostgreSQL.');
    }

    /** The driver of the default database connection. A test can replace it. */
    protected function databaseDriver(): string
    {
        $connection = (string) config('database.default');

        return (string) config("database.connections.{$connection}.driver");
    }

    /** The PHP version. A test can replace it. */
    protected function phpVersion(): string
    {
        return PHP_VERSION;
    }

    private function repair(string $id): void
    {
        try {
            match ($id) {
                'storage_link' => $this->callQuietly('storage:link'),
                'spool' => @mkdir((string) config('rustybar.ingest.spool_path'), 0775, true),
            };
        } catch (Throwable) {
            // The check runs again after the repair and reports the result.
        }
    }

    /**
     * Runs the Artisan command of a repair with no output.
     *
     * `Artisan::call()` replaces the output that `Artisan::output()` returns.
     * A caller that runs `rustybar:doctor --fix --json` in the same process
     * then reads the line of the repair command instead of the JSON object.
     * This method runs the command directly, so the JSON object stays the only
     * output.
     */
    private function callQuietly(string $command): int
    {
        $input = new ArrayInput([]);
        $input->setInteractive(false);

        return $this->artisan->all()[$command]->run($input, new NullOutput);
    }
}
