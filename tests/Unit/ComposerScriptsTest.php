<?php

namespace Tests\Unit;

use Tests\TestCase;

/**
 * `composer dev` starts the app with no Rust. `composer dev:ingest` starts the
 * same processes and the Rust ingest. These tests keep the two scripts in step,
 * and keep cargo out of the PHP checks.
 */
class ComposerScriptsTest extends TestCase
{
    private static function file(string $path): string
    {
        return (string) file_get_contents(dirname(__DIR__, 2).'/'.$path);
    }

    /**
     * @return array<string, array<int, string>>
     */
    private static function scripts(): array
    {
        $composer = json_decode(self::file('composer.json'), true, flags: JSON_THROW_ON_ERROR);

        return $composer['scripts'];
    }

    /**
     * The quoted commands of the `concurrently` line of a script.
     *
     * @return array<int, string>
     */
    private static function processes(string $script): array
    {
        $line = collect(self::scripts()[$script])->first(fn (string $step) => str_starts_with($step, 'npx concurrently'));
        self::assertIsString($line, "composer {$script} has no concurrently line.");

        preg_match_all('/ "([^"#][^"]*)"/', $line, $matches);

        return $matches[1];
    }

    public function test_dev_ingest_starts_the_rust_ingest_with_cargo(): void
    {
        $this->assertArrayHasKey('dev:ingest', self::scripts());

        $ingest = collect(self::processes('dev:ingest'))->filter(fn (string $command) => str_contains($command, 'cargo run'));

        $this->assertCount(1, $ingest);
        $this->assertStringContainsString('cargo run --locked --manifest-path ingest/Cargo.toml -p rustybar-ingest', $ingest->first());
    }

    public function test_dev_ingest_starts_each_process_of_dev(): void
    {
        $dev = self::processes('dev');

        $this->assertNotEmpty($dev);
        $this->assertSame($dev, array_slice(self::processes('dev:ingest'), 0, count($dev)));
        $this->assertContains('Composer\\Config::disableProcessTimeout', self::scripts()['dev:ingest']);
    }

    public function test_dev_and_the_php_checks_do_not_run_cargo(): void
    {
        foreach (['dev', 'check', 'test', 'test:lint', 'analyse'] as $script) {
            $this->assertStringNotContainsString('cargo', implode("\n", self::scripts()[$script]), "composer {$script} runs cargo.");
        }
    }

    /**
     * The line stays a comment. CI copies .env.example to .env, and the PHP
     * tests expect the default spool of config/rustybar.php.
     */
    public function test_the_env_example_names_the_spool_that_dev_ingest_uses(): void
    {
        $this->assertMatchesRegularExpression('/^# RUSTYBAR_SPOOL_DIR=storage\/app\/spool$/m', self::file('.env.example'));

        $ingest = collect(self::processes('dev:ingest'))->first(fn (string $command) => str_contains($command, 'cargo run'));
        $this->assertStringContainsString('RUSTYBAR_SPOOL_DIR=storage/app/spool', $ingest);
    }

    public function test_contributing_names_the_default_address_of_the_ingest(): void
    {
        preg_match('/pub const DEFAULT_ADDR: &str = "([^"]+)";/', self::file('ingest/crates/rustybar-ingest/src/lib.rs'), $match);
        $this->assertNotEmpty($match);

        $contributing = self::file('CONTRIBUTING.md');

        $this->assertStringContainsString('composer dev:ingest', $contributing);
        $this->assertStringContainsString("http://<key>@{$match[1]}/<project id>", $contributing);
        $this->assertStringContainsString('(compat/README.md)', $contributing);
    }
}
