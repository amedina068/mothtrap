<?php

namespace Tests\Unit;

use PHPUnit\Framework\Attributes\DataProvider;
use Tests\TestCase;

/**
 * The Docker image reads lists, addresses and defaults that the app and the
 * Rust ingest also hold. These tests fail when the two sides are different.
 */
class DockerRuntimeFilesTest extends TestCase
{
    private const SERVICES = ['rustybar-ingest', 'rustybar-queue', 'rustybar-scheduler', 'rustybar-alerts', 'rustybar-caddy', 'rustybar-ready'];

    private static function file(string $path): string
    {
        return (string) file_get_contents(dirname(__DIR__, 2).'/'.$path);
    }

    /**
     * @return array<int, array{0: string, 1: string}>
     */
    public static function imageDefaults(): array
    {
        return [
            ['DB_CONNECTION', 'sqlite'],
            ['DB_DATABASE', '/data/database.sqlite'],
            ['QUEUE_CONNECTION', 'database'],
            ['CACHE_STORE', 'file'],
            ['SESSION_DRIVER', 'file'],
            ['APP_KEY_FILE', '/data/.secrets/app_key'],
            ['LARAVEL_STORAGE_PATH', '/data/storage'],
            ['HEALTHCHECK_PATH', '/up'],
            ['RUSTYBAR_INGEST_ADDR', '127.0.0.1:8081'],
            ['RUSTYBAR_INGEST_HEALTH_URL', 'http://127.0.0.1:8081/healthz'],
        ];
    }

    #[DataProvider('imageDefaults')]
    public function test_the_image_sets_the_default(string $name, string $value): void
    {
        $this->assertMatchesRegularExpression('/^\s+'.preg_quote("{$name}={$value}", '/').'\s/m', self::file('Dockerfile'));
    }

    public function test_the_ingest_listens_where_nginx_and_the_image_expect_it(): void
    {
        preg_match('/pub const DEFAULT_ADDR: &str = "([^"]+)";/', self::file('ingest/crates/rustybar-ingest/src/lib.rs'), $match);
        $nginx = self::file('deploy/docker/nginx/rustybar-ingest.conf');

        $this->assertSame('127.0.0.1:8081', $match[1] ?? null);
        $this->assertSame(3, substr_count($nginx, "proxy_pass http://{$match[1]}"));
    }

    public function test_nginx_sends_the_ingest_routes_to_the_rust_binary(): void
    {
        $nginx = self::file('deploy/docker/nginx/rustybar-ingest.conf');

        $this->assertStringContainsString('location ~ ^/api/[0-9]+/(envelope|store)/ {', $nginx);
        $this->assertStringContainsString('location ^~ /api/1/item/ {', $nginx);
        $this->assertStringContainsString('location = /ingest/healthz {', $nginx);
        $this->assertStringContainsString('proxy_pass http://127.0.0.1:8081/healthz;', $nginx);
        $this->assertStringContainsString('COPY deploy/docker/nginx/rustybar-ingest.conf /etc/nginx/server-opts.d/rustybar-ingest.conf', self::file('Dockerfile'));
    }

    /**
     * @return array<string, array{0: string, 1: string}>
     */
    public static function optOuts(): array
    {
        return [
            'ingest' => ['rustybar-ingest', 'RUSTYBAR_INGEST'],
            'queue' => ['rustybar-queue', 'RUSTYBAR_QUEUE_WORKER'],
            'scheduler' => ['rustybar-scheduler', 'RUSTYBAR_SCHEDULER'],
            'alerts' => ['rustybar-alerts', 'RUSTYBAR_ALERTS'],
            'caddy' => ['rustybar-caddy', 'CADDY_ENABLED'],
        ];
    }

    #[DataProvider('optOuts')]
    public function test_each_service_has_an_opt_out_variable(string $service, string $variable): void
    {
        $run = self::file("deploy/docker/s6-rc.d/{$service}/run");

        $this->assertStringStartsWith('#!/command/with-contenv sh', $run);
        $this->assertStringContainsString("\"\${{$variable}:-true}\" != \"true\"", $run);
        $this->assertStringContainsString('exec /command/s6-pause', $run);
    }

    public function test_the_image_registers_each_service(): void
    {
        $dockerfile = self::file('Dockerfile');

        preg_match('/for service in ([a-z -]+); do \\\\\n\s+echo longrun/', $dockerfile, $match);

        $this->assertSame(self::SERVICES, explode(' ', trim($match[1] ?? '')));

        foreach (self::SERVICES as $service) {
            $this->assertFileExists(dirname(__DIR__, 2)."/deploy/docker/s6-rc.d/{$service}/run");
        }
    }

    public function test_the_alerts_service_runs_the_dispatcher_in_a_loop(): void
    {
        $run = self::file('deploy/docker/s6-rc.d/rustybar-alerts/run');

        $this->assertStringContainsString('exec php artisan rustybar:alerts:dispatch --loop --sleep=2 --max-time=3600', $run);
        $this->assertStringContainsString('cd /var/www/html || exit 1', $run);
        $this->assertTrue(is_executable(dirname(__DIR__, 2).'/deploy/docker/s6-rc.d/rustybar-alerts/run'));
    }

    public function test_the_ready_service_waits_for_the_ingest_and_prints_the_url_last(): void
    {
        $dockerfile = self::file('Dockerfile');
        $ready = self::file('deploy/docker/s6-rc.d/rustybar-ready/run');

        $this->assertMatchesRegularExpression('/for service in nginx php-fpm rustybar-ingest rustybar-queue rustybar-scheduler; do/', $dockerfile);
        $this->assertStringContainsString('echo "✓ rustybar is ready (${seconds}s)"', $ready);
        $this->assertStringContainsString('echo "→ Open ${open_url}"', $ready);
        $this->assertStringContainsString('php artisan rustybar:setup-url --no-ansi', $ready);
        $this->assertStringEndsWith("exec /command/s6-pause\n", $ready);
    }

    public function test_the_image_has_the_database_clients(): void
    {
        $dockerfile = self::file('Dockerfile');

        $this->assertMatchesRegularExpression('/^\s+sqlite3\s/m', $dockerfile);
        $this->assertMatchesRegularExpression('/^\s+postgresql-client\s/m', $dockerfile);
    }

    public function test_the_image_checks_its_health_on_the_up_route(): void
    {
        $dockerfile = self::file('Dockerfile');

        $this->assertMatchesRegularExpression('/^HEALTHCHECK .*--start-period=\d+s/m', $dockerfile);
        $this->assertStringContainsString('${HEALTHCHECK_PATH}', $dockerfile);
    }

    public function test_the_data_script_writes_the_key_file_and_the_spool_folder(): void
    {
        $script = self::file('deploy/docker/entrypoint.d/05-rustybar-data.sh');

        $this->assertStringContainsString('${APP_KEY_FILE:-$data_dir/.secrets/app_key}', $script);
        $this->assertStringContainsString('umask 077', $script);
        $this->assertStringContainsString('"$data_dir/spool"', $script);
        $this->assertStringContainsString('"$data_dir/caddy"', $script);
    }

    public function test_the_setup_script_prepares_the_instance(): void
    {
        $this->assertStringContainsString(
            'php /var/www/html/artisan rustybar:install --prepare --no-interaction',
            self::file('deploy/docker/entrypoint.d/60-rustybar-setup.sh'),
        );
    }

    /**
     * Each start makes a new setup token before the web server starts. A
     * setup URL from an old log stops working after a restart.
     */
    public function test_the_setup_script_rotates_the_setup_token_on_each_start(): void
    {
        $script = self::file('deploy/docker/entrypoint.d/60-rustybar-setup.sh');
        $rotate = strpos($script, 'php /var/www/html/artisan rustybar:setup-url --rotate');

        $this->assertNotFalse($rotate);
        // The rotation runs also when RUSTYBAR_PREPARE_ON_START is false.
        $this->assertLessThan(strpos($script, 'RUSTYBAR_PREPARE_ON_START:-false'), $rotate);
    }

    /**
     * The Rust stage runs on the build platform and cross-compiles a static
     * musl binary, so a multi-arch build does not run Rust under QEMU.
     */
    public function test_the_rust_stage_cross_compiles_with_the_pinned_toolchain(): void
    {
        $dockerfile = self::file('Dockerfile');
        preg_match('/channel = "([0-9.]+)"/', self::file('ingest/rust-toolchain.toml'), $toolchain);

        $this->assertStringContainsString("ARG RUST_IMAGE=rust:{$toolchain[1]}-slim-trixie", $dockerfile);
        $this->assertMatchesRegularExpression('/^FROM --platform=\$BUILDPLATFORM \$\{RUST_IMAGE\} AS ingest$/m', $dockerfile);
        $this->assertStringContainsString('x86_64-unknown-linux-musl', $dockerfile);
        $this->assertStringContainsString('aarch64-unknown-linux-musl', $dockerfile);
        $this->assertStringContainsString('cargo zigbuild', $dockerfile);
        $this->assertStringContainsString('/usr/local/bin/rustybar-ingest', $dockerfile);
    }

    public function test_the_compose_files_offer_postgres_17_behind_a_profile(): void
    {
        foreach (['docker-compose.yml', 'docker-compose.image.yml'] as $file) {
            $compose = self::file($file);

            $this->assertMatchesRegularExpression('/^  postgres:\n    image: postgres:17-alpine\n    profiles: \["postgres"\]$/m', $compose, $file);
            $this->assertStringContainsString('DB_HOST: postgres', $compose, $file);
            $this->assertStringContainsString('- data:/data', $compose, $file);
        }

        $this->assertStringContainsString('image: ${RUSTYBAR_IMAGE:-ghcr.io/amedina068/rustybar}:${RUSTYBAR_VERSION:-latest}', self::file('docker-compose.image.yml'));
    }

    public function test_the_build_context_has_no_rust_build_output(): void
    {
        $this->assertMatchesRegularExpression('/^ingest\/target$/m', self::file('.dockerignore'));
    }

    /**
     * Laravel Boost and the coding agents read these files. The image does
     * not need them, and `.mcp.json` starts a dev MCP server.
     *
     * @return array<string, array{0: string}>
     */
    public static function agentFiles(): array
    {
        $paths = ['.mcp.json', '.ai', 'AGENTS.md', 'CLAUDE.md', 'boost.json', '.cursor', '.junie'];

        return array_combine($paths, array_map(fn (string $path): array => [$path], $paths));
    }

    #[DataProvider('agentFiles')]
    public function test_the_build_context_has_no_agent_files(string $path): void
    {
        $this->assertMatchesRegularExpression('/^'.preg_quote($path, '/').'$/m', self::file('.dockerignore'));
    }
}
