<?php

namespace Tests\Feature\Database;

use Illuminate\Foundation\Testing\RefreshDatabase;
use Illuminate\Support\Facades\DB;
use Illuminate\Support\Facades\Schema;
use PHPUnit\Framework\Attributes\DataProvider;
use Tests\TestCase;

/**
 * docs/schema.md is the contract between Laravel and the Rust ingest. These
 * tests fail when a documented table has a column, a type or a null rule
 * that is different from the database. They run on SQLite and on Postgres,
 * and each run checks the type column of its own driver.
 */
class SchemaDocumentTest extends TestCase
{
    use RefreshDatabase;

    /**
     * The tables that Rust reads or writes. Each one must be in the document.
     */
    private const RUST_TABLES = [
        'migrations', 'projects', 'project_keys', 'issues', 'events', 'event_tags',
        'issue_hourly_counts', 'issue_environments', 'issue_releases', 'issue_signals',
        'releases', 'environments', 'alert_rules',
    ];

    private const OWNERS = ['Laravel', 'Rust', 'Laravel, Rust'];

    /**
     * @return array<string, list<array{column: string, sqlite: string, pgsql: string, nullable: bool, owner: string}>>
     */
    private static function document(): array
    {
        $markdown = (string) file_get_contents(dirname(__DIR__, 3).'/docs/schema.md');
        $tables = [];
        $current = null;

        foreach (preg_split('/\R/', $markdown) as $line) {
            if (preg_match('/^### `([a-z_]+)`$/', $line, $match)) {
                $current = $match[1];
                $tables[$current] = [];

                continue;
            }

            if ($current !== null && preg_match('/^\| `([a-z_]+)` \| `([^`]+)` \| `([^`]+)` \| (yes|no) \| ([^|]+) \|/', $line, $match)) {
                $tables[$current][] = [
                    'column' => $match[1],
                    'sqlite' => $match[2],
                    'pgsql' => $match[3],
                    'nullable' => $match[4] === 'yes',
                    'owner' => trim($match[5]),
                ];
            }
        }

        return $tables;
    }

    /**
     * @return array<string, array{0: string}>
     */
    public static function documentedTables(): array
    {
        return collect(array_keys(self::document()))
            ->mapWithKeys(fn (string $table): array => [$table => [$table]])
            ->all();
    }

    public function test_the_document_has_each_table_that_rust_uses(): void
    {
        $missing = array_diff(self::RUST_TABLES, array_keys(self::document()));

        $this->assertSame([], array_values($missing), 'docs/schema.md has no section for these tables.');
    }

    public function test_each_table_that_only_laravel_uses_exists(): void
    {
        $markdown = (string) file_get_contents(dirname(__DIR__, 3).'/docs/schema.md');
        preg_match('/^## Tables that only Laravel uses\R+(.+)$/m', $markdown, $section);
        preg_match_all('/`([a-z_]+)`/', $section[1] ?? '', $names);

        $this->assertNotSame([], $names[1], 'docs/schema.md has no list of the tables that only Laravel uses.');
        $this->assertSame(
            [],
            array_values(array_filter($names[1], fn (string $table): bool => ! Schema::hasTable($table))),
            'docs/schema.md lists tables that the database does not have.',
        );
    }

    #[DataProvider('documentedTables')]
    public function test_the_document_matches_the_database(string $table): void
    {
        $driver = DB::getDriverName();
        $documented = collect(self::document()[$table])->keyBy('column');
        $actual = collect(Schema::getColumns($table))->keyBy('name');

        $this->assertSame(
            $actual->keys()->sort()->values()->all(),
            $documented->keys()->sort()->values()->all(),
            "The columns of {$table} in docs/schema.md are not the columns of the database.",
        );

        foreach ($actual as $name => $column) {
            $row = $documented[$name];

            $this->assertSame($column['type'], $row[$driver], "{$table}.{$name}: the {$driver} type in docs/schema.md is wrong.");
            $this->assertSame($column['nullable'], $row['nullable'], "{$table}.{$name}: the null rule in docs/schema.md is wrong.");
            $this->assertContains($row['owner'], self::OWNERS, "{$table}.{$name}: the writer must be one of ".implode(', ', self::OWNERS).'.');
        }
    }
}
