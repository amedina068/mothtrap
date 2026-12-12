<?php

namespace Tests\Feature\Agent;

use App\Alerts\Senders\EmailSender;
use App\Models\IssueSignal;
use App\Models\ProjectKey;
use App\Support\Instance\Heartbeats;
use App\Support\Instance\IngestHealth;
use App\Support\Instance\InstanceDoctor;
use App\Support\Instance\InstanceStatus;
use Illuminate\Contracts\Console\Kernel;
use Illuminate\Foundation\Testing\RefreshDatabase;
use Illuminate\Support\Facades\Artisan;
use Illuminate\Support\Facades\DB;
use Illuminate\Support\Facades\File;
use Illuminate\Support\Facades\Http;
use Tests\Concerns\CreatesOwner;
use Tests\Concerns\RunsJsonCommands;
use Tests\TestCase;

class DoctorCommandTest extends TestCase
{
    use CreatesOwner, RefreshDatabase, RunsJsonCommands;

    private string $spool;

    protected function setUp(): void
    {
        parent::setUp();
        Http::preventStrayRequests();
        Http::fake(['http://127.0.0.1:8081/healthz' => Http::response(['status' => 'ok', 'version' => '0.1.0'])]);

        $this->spool = storage_path('framework/testing/spool-'.getmypid());
        File::deleteDirectory($this->spool);
        File::ensureDirectoryExists($this->spool);
        config(['rustybar.ingest.spool_path' => $this->spool, 'rustybar.ingest.spool_max_mb' => 1]);
    }

    protected function tearDown(): void
    {
        File::deleteDirectory($this->spool);
        parent::tearDown();
    }

    /**
     * @param  array<string, mixed>  $json
     * @return array<string, array{id: string, status: string, message: string, fix: string}>
     */
    private function checks(array $json): array
    {
        return collect($json['data']['checks'])->keyBy('id')->all();
    }

    public function test_the_checks_of_a_new_install(): void
    {
        $this->createOwner();

        [$exit, $json] = $this->runJson('rustybar:doctor');

        $checks = $this->checks($json);
        $this->assertSame([
            'app_key', 'database', 'migrations', 'schema_marker', 'storage_writable', 'storage_link', 'ingest', 'spool',
            'queue_heartbeat', 'scheduler_heartbeat', 'alert_dispatcher', 'cache_store', 'mail', 'owner',
            'app_env', 'app_debug', 'sqlite_php',
        ], array_keys($checks));
        $this->assertSame('ok', $checks['database']['status']);
        $this->assertSame('ok', $checks['schema_marker']['status']);
        $this->assertSame('ok', $checks['ingest']['status']);
        $this->assertSame('ok', $checks['spool']['status']);
        $this->assertSame('ok', $checks['alert_dispatcher']['status']);
        // MAIL_MAILER=array in the tests: a new install has no mail yet.
        $this->assertSame('warn', $checks['mail']['status']);
        $this->assertNotSame('', $checks['mail']['fix']);
        $this->assertSame(count($checks), array_sum($json['data']['summary']));

        foreach ($checks as $check) {
            $this->assertSame($check['status'] === 'ok', $check['fix'] === '', $check['id']);
        }

        // A warning does not change the exit code.
        $failed = array_filter($checks, fn (array $check): bool => $check['status'] === 'fail');
        $this->assertSame($failed === [] ? 0 : 1, $exit);
        $this->assertCount(count($failed), $json['errors']);
    }

    public function test_an_ingest_that_does_not_answer_fails(): void
    {
        Http::fake(['http://127.0.0.1:8081/healthz' => Http::failedConnection()]);

        [$exit, $json] = $this->runJson('rustybar:doctor');

        $this->assertSame(1, $exit);
        $this->assertSame('fail', $this->checks($json)['ingest']['status']);
        $this->assertContains('ingest', array_column($json['errors'], 'code'));
    }

    public function test_the_spool_check_reads_the_size_and_the_limit(): void
    {
        File::put($this->spool.'/segment-00000000000000000001.log', str_repeat('x', 870_000));

        [, $json] = $this->runJson('rustybar:doctor');
        $this->assertSame('warn', $this->checks($json)['spool']['status']);

        File::put($this->spool.'/segment-00000000000000000002.log', str_repeat('x', 200_000));

        [$exit, $json] = $this->runJson('rustybar:doctor');
        $this->assertSame('fail', $this->checks($json)['spool']['status']);
        $this->assertStringContainsString('429', $this->checks($json)['spool']['message']);
        $this->assertSame(1, $exit);
    }

    /**
     * Loads config/rustybar.php with RUSTYBAR_SPOOL_DIR set to a value, or
     * not set for null. The .env file of the run has no effect on the result.
     *
     * @return array<string, mixed>
     */
    private function configWithSpoolDir(?string $value): array
    {
        $saved = [$_SERVER['RUSTYBAR_SPOOL_DIR'] ?? null, $_ENV['RUSTYBAR_SPOOL_DIR'] ?? null, getenv('RUSTYBAR_SPOOL_DIR') ?: null];
        self::setSpoolDir($value, $value, $value);

        try {
            return require base_path('config/rustybar.php');
        } finally {
            self::setSpoolDir(...$saved);
        }
    }

    /**
     * Sets or removes RUSTYBAR_SPOOL_DIR in the three sources that env() reads.
     */
    private static function setSpoolDir(?string $server, ?string $env, ?string $process): void
    {
        if ($server === null) {
            unset($_SERVER['RUSTYBAR_SPOOL_DIR']);
        } else {
            $_SERVER['RUSTYBAR_SPOOL_DIR'] = $server;
        }

        if ($env === null) {
            unset($_ENV['RUSTYBAR_SPOOL_DIR']);
        } else {
            $_ENV['RUSTYBAR_SPOOL_DIR'] = $env;
        }

        putenv($process === null ? 'RUSTYBAR_SPOOL_DIR' : "RUSTYBAR_SPOOL_DIR={$process}");
    }

    public function test_a_relative_spool_folder_starts_at_the_project_folder(): void
    {
        $this->assertSame(base_path('storage/app/spool'), $this->configWithSpoolDir('storage/app/spool')['ingest']['spool_path']);
        $this->assertSame('/srv/rustybar/spool', $this->configWithSpoolDir('/srv/rustybar/spool')['ingest']['spool_path']);
    }

    public function test_the_spool_limit_comes_from_the_variable_of_the_ingest(): void
    {
        $config = $this->configWithSpoolDir(null);
        $this->assertSame(512, $config['ingest']['spool_max_mb']);
        $this->assertSame('/data/spool', $config['ingest']['spool_path']);
        $this->assertStringContainsString("env('RUSTYBAR_SPOOL_MAX_MB', 512)", (string) file_get_contents(base_path('config/rustybar.php')));
        $this->assertStringContainsString("env('RUSTYBAR_SPOOL_DIR', '/data/spool')", (string) file_get_contents(base_path('config/rustybar.php')));

        $this->assertSame(1_048_576, app(IngestHealth::class)->spool()['limit_bytes']);
    }

    public function test_fix_creates_a_missing_spool_folder_and_runs_no_unsafe_fix(): void
    {
        File::deleteDirectory($this->spool);

        [, $json] = $this->runJson('rustybar:doctor');
        $this->assertSame('warn', $this->checks($json)['spool']['status']);
        $this->assertDirectoryDoesNotExist($this->spool);

        [, $json] = $this->runJson('rustybar:doctor', ['--fix' => true]);
        $spool = $this->checks($json)['spool'];
        $this->assertSame('ok', $spool['status']);
        $this->assertTrue($spool['fixed']);
        $this->assertDirectoryExists($this->spool);
        $this->assertSame(['storage_link', 'spool'], InstanceDoctor::SAFE_FIXES);
    }

    public function test_the_schema_marker_must_have_run(): void
    {
        DB::table('migrations')->where('migration', IngestHealth::SCHEMA_MIGRATION)->delete();

        [$exit, $json] = $this->runJson('rustybar:doctor');

        $this->assertSame(1, $exit);
        $this->assertSame('fail', $this->checks($json)['schema_marker']['status']);
    }

    public function test_the_schema_marker_is_the_migration_that_rust_expects(): void
    {
        $source = (string) file_get_contents(base_path('ingest/crates/ingest-db/src/schema.rs'));
        preg_match('/pub const EXPECTED_MIGRATION: &str = "([^"]+)";/', $source, $match);

        $this->assertSame($match[1] ?? null, IngestHealth::SCHEMA_MIGRATION);
    }

    public function test_the_alert_dispatcher_warns_when_signals_wait(): void
    {
        $this->createOwner();
        IssueSignal::factory()->create(['created_at' => now()->subMinutes(20)]);
        IssueSignal::factory()->create(['created_at' => now()]);

        [, $json] = $this->runJson('rustybar:doctor');

        $check = $this->checks($json)['alert_dispatcher'];
        $this->assertSame('warn', $check['status']);
        $this->assertStringContainsString('1 alert signal', $check['message']);
        $this->assertStringContainsString('rustybar-alerts', $check['fix']);
        $this->assertStringContainsString('php artisan rustybar:alerts:dispatch --loop', $check['fix']);
        $this->assertArrayHasKey('rustybar:alerts:dispatch', Artisan::all());
    }

    public function test_fresh_heartbeats_are_ok(): void
    {
        config(['queue.default' => 'database']);
        Heartbeats::beat(Heartbeats::QUEUE);
        Heartbeats::beat(Heartbeats::SCHEDULER);

        [, $json] = $this->runJson('rustybar:doctor');

        $this->assertSame('ok', $this->checks($json)['queue_heartbeat']['status']);
        $this->assertSame('ok', $this->checks($json)['scheduler_heartbeat']['status']);
    }

    public function test_fix_with_json_writes_one_json_object(): void
    {
        $exit = Artisan::call('rustybar:doctor', ['--fix' => true, '--json' => true]);

        $this->assertIsArray(json_decode(Artisan::output(), true));
        $this->assertContains($exit, [0, 1]);
    }

    public function test_the_output_masks_a_token(): void
    {
        $token = ProjectKey::factory()->create()->public_key;
        $url = "http://127.0.0.1:8081/healthz?key={$token}";
        config(['rustybar.ingest.health_url' => $url]);
        Http::fake([$url => Http::failedConnection()]);

        [, $json, $raw] = $this->runJson('rustybar:doctor');
        Artisan::call('rustybar:doctor');
        $text = Artisan::output();

        $masked = substr($token, 0, 4).str_repeat('•', strlen($token) - 4);
        $this->assertStringContainsString($masked, $this->checks($json)['ingest']['message']);
        $this->assertStringNotContainsString($token, $raw);
        $this->assertStringNotContainsString($token, $text);
    }

    public function test_a_production_install_gets_no_environment_warning(): void
    {
        $this->app['env'] = 'production';
        config(['app.debug' => false]);

        [, $json] = $this->runJson('rustybar:doctor');

        $this->assertSame('ok', $this->checks($json)['app_env']['status']);
        $this->assertSame('ok', $this->checks($json)['app_debug']['status']);
    }

    public function test_an_environment_that_is_not_production_warns(): void
    {
        $this->app['env'] = 'local';
        config(['app.debug' => false]);

        [$exit, $json] = $this->runJson('rustybar:doctor');

        $check = $this->checks($json)['app_env'];
        $this->assertSame('warn', $check['status']);
        $this->assertStringContainsString('APP_ENV is local', $check['message']);
        $this->assertStringContainsString('APP_ENV=production', $check['fix']);
        $this->assertSame('ok', $this->checks($json)['app_debug']['status']);
        $this->assertNotContains('app_env', array_column($json['errors'], 'code'));
        $this->assertSame(0, $exit);
    }

    public function test_debug_mode_warns(): void
    {
        $this->app['env'] = 'production';
        config(['app.debug' => true]);

        [$exit, $json] = $this->runJson('rustybar:doctor');

        $check = $this->checks($json)['app_debug'];
        $this->assertSame('warn', $check['status']);
        $this->assertStringContainsString('APP_DEBUG is true', $check['message']);
        $this->assertStringContainsString('APP_DEBUG=false', $check['fix']);
        $this->assertSame('ok', $this->checks($json)['app_env']['status']);
        $this->assertSame(0, $exit);
    }

    public function test_sqlite_on_php_8_3_warns(): void
    {
        $this->useSqliteOnPhp('8.3.14');

        [$exit, $json] = $this->runJson('rustybar:doctor');

        $check = $this->checks($json)['sqlite_php'];
        $this->assertSame('warn', $check['status']);
        $this->assertStringContainsString('PHP 8.3.14', $check['message']);
        $this->assertStringContainsString('IMMEDIATE', $check['message']);
        $this->assertStringContainsString('database is locked', $check['message']);
        $this->assertStringContainsString('PHP 8.4', $check['fix']);
        $this->assertSame(0, $exit);
    }

    public function test_sqlite_on_php_8_4_is_ok(): void
    {
        $this->useSqliteOnPhp('8.4.1');

        [, $json] = $this->runJson('rustybar:doctor');

        $this->assertSame('ok', $this->checks($json)['sqlite_php']['status']);
    }

    private function useSqliteOnPhp(string $version): void
    {
        $this->app->bind(InstanceDoctor::class, fn ($app) => new class($app->make(InstanceStatus::class), $app->make(IngestHealth::class), $app->make(Kernel::class), $version) extends InstanceDoctor
        {
            public function __construct(InstanceStatus $status, IngestHealth $ingest, Kernel $artisan, private string $version)
            {
                parent::__construct($status, $ingest, $artisan);
            }

            protected function phpVersion(): string
            {
                return $this->version;
            }

            protected function databaseDriver(): string
            {
                return 'sqlite';
            }
        });
    }

    public function test_the_mail_check_shows_the_mail_health_of_the_channels_page(): void
    {
        config(['mail.default' => 'failover', 'mail.mailers.failover.mailers' => ['log']]);

        [, $json] = $this->runJson('rustybar:doctor');

        $check = $this->checks($json)['mail'];
        $this->assertSame('warn', $check['status']);
        $this->assertStringStartsWith((string) app(EmailSender::class)->health(), $check['message']);
        $this->assertStringContainsString('written to the log, not sent', $check['message']);

        config(['mail.mailers.failover.mailers' => ['smtp', 'log']]);

        [, $json] = $this->runJson('rustybar:doctor');

        $this->assertSame('ok', $this->checks($json)['mail']['status']);
    }

    public function test_the_text_output_has_a_fix_line_for_each_problem(): void
    {
        Artisan::call('rustybar:doctor');
        $output = Artisan::output();

        $this->assertStringContainsString('owner', $output);
        $this->assertStringContainsString('Fix: ', $output);
        $this->assertMatchesRegularExpression('/\d+ ok, \d+ warn, \d+ fail\./', $output);
    }
}
