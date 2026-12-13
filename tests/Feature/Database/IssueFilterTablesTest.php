<?php

namespace Tests\Feature\Database;

use App\Models\Issue;
use App\Models\Organization;
use App\Support\DemoData;
use Illuminate\Foundation\Testing\RefreshDatabase;
use Illuminate\Support\Facades\DB;
use Illuminate\Support\Facades\Schema;
use PHPUnit\Framework\Attributes\DataProvider;
use Tests\Concerns\CreatesWorkspace;
use Tests\Concerns\RunsJsonCommands;
use Tests\TestCase;

/**
 * The pair tables `issue_environments` and `issue_releases`. The Rust ingest
 * writes one row for each distinct (issue, value) pair, and the issue filters
 * read them. The tests run on SQLite and on Postgres.
 */
class IssueFilterTablesTest extends TestCase
{
    use CreatesWorkspace;
    use RefreshDatabase;
    use RunsJsonCommands;

    private const MIGRATION = '2026_12_12_000100_create_issue_filter_tables';

    /**
     * The length of each value column. Rust cuts a longer value to it.
     */
    private const LENGTHS = ['environment' => 64, 'release' => 200];

    /**
     * @return array<string, array{0: string, 1: string}>
     */
    public static function pairTables(): array
    {
        return [
            'environments' => ['issue_environments', 'environment'],
            'releases' => ['issue_releases', 'release'],
        ];
    }

    public function test_the_migration_sorts_after_the_first_ingest_schema(): void
    {
        $this->assertFileExists(database_path('migrations/'.self::MIGRATION.'.php'));
        $this->assertGreaterThan(0, strcmp(self::MIGRATION, '2026_12_11_000900_ingest_schema_v1'));
    }

    #[DataProvider('pairTables')]
    public function test_the_columns(string $table, string $column): void
    {
        $columns = collect(Schema::getColumns($table))->keyBy('name');
        $length = self::LENGTHS[$column];

        $this->assertEqualsCanonicalizing(['issue_id', 'project_id', $column], $columns->keys()->all());
        $this->assertFalse($columns->contains('nullable', true), "{$table} has a nullable column.");

        if (DB::getDriverName() === 'pgsql') {
            $this->assertSame('bigint', $columns['project_id']['type']);
            $this->assertSame('bigint', $columns['issue_id']['type']);
            $this->assertSame("character varying({$length})", $columns[$column]['type']);
        }
    }

    #[DataProvider('pairTables')]
    public function test_the_primary_key_and_the_filter_index(string $table, string $column): void
    {
        $indexes = collect(Schema::getIndexes($table));

        $this->assertSame(['issue_id', $column], $indexes->firstWhere('primary', true)['columns'] ?? null);

        $filter = $indexes->firstWhere('name', "{$table}_project_id_{$column}_issue_id_index");
        $this->assertNotNull($filter, "{$table} has no filter index.");
        $this->assertSame(['project_id', $column, 'issue_id'], $filter['columns']);
        $this->assertFalse($filter['unique']);
    }

    #[DataProvider('pairTables')]
    public function test_only_the_issue_has_a_foreign_key(string $table, string $column): void
    {
        $keys = Schema::getForeignKeys($table);

        $this->assertCount(1, $keys, "{$table} must have one foreign key, not one on project_id or {$column}.");
        $this->assertSame(['issue_id'], $keys[0]['columns']);
        $this->assertSame('issues', $keys[0]['foreign_table']);
        $this->assertSame('cascade', strtolower((string) $keys[0]['on_delete']));
    }

    #[DataProvider('pairTables')]
    public function test_the_ingest_insert_ignores_a_second_row(string $table, string $column): void
    {
        $issue = Issue::factory()->create();
        $length = self::LENGTHS[$column];
        $sql = "insert into {$table} (project_id, issue_id, \"{$column}\") values (?, ?, ?) "
            ."on conflict (issue_id, \"{$column}\") do nothing";
        $longest = str_repeat('é', $length);

        DB::statement($sql, [$issue->project_id, $issue->id, 'production']);
        DB::statement($sql, [$issue->project_id, $issue->id, 'production']);
        DB::statement($sql, [$issue->project_id, $issue->id, $longest]);

        $this->assertSame(2, DB::table($table)->count());
        $this->assertSame($longest, DB::table($table)->where($column, '!=', 'production')->value($column));
    }

    #[DataProvider('pairTables')]
    public function test_deleting_an_issue_deletes_its_pairs(string $table, string $column): void
    {
        if (DB::getDriverName() === 'sqlite') {
            $this->assertSame(1, (int) DB::selectOne('PRAGMA foreign_keys')->foreign_keys);
        }

        $issue = Issue::factory()->create();
        $other = Issue::factory()->for($issue->project)->create();
        DB::table($table)->insert([
            ['project_id' => $issue->project_id, 'issue_id' => $issue->id, $column => 'a'],
            ['project_id' => $issue->project_id, 'issue_id' => $issue->id, $column => 'b'],
            ['project_id' => $issue->project_id, 'issue_id' => $other->id, $column => 'a'],
        ]);

        $issue->delete();

        $this->assertSame([$other->id], DB::table($table)->pluck('issue_id')->map(fn ($id): int => (int) $id)->all());
    }

    public function test_deleting_a_project_leaves_no_pairs(): void
    {
        [$user, $project] = $this->workspace();
        $issue = Issue::factory()->for($project)->create();
        $kept = Issue::factory()->create();
        $this->pairs($issue);
        $this->pairs($kept);

        $this->actingAs($user)->delete("/projects/{$project->id}", ['confirm_name' => 'Checkout'])->assertRedirect('/projects');

        foreach (self::pairTables() as [$table]) {
            $this->assertSame(0, DB::table($table)->where('project_id', $project->id)->count(), $table);
            $this->assertSame(1, DB::table($table)->where('project_id', $kept->project_id)->count(), $table);
        }
    }

    public function test_a_fresh_demo_leaves_no_pairs_of_the_old_demo(): void
    {
        $this->runJson('rustybar:demo');
        $old = Organization::query()->where('slug', DemoData::ORGANIZATION_SLUG)->sole();
        $projects = $old->projects()->pluck('id');
        Issue::query()->whereIn('project_id', $projects)->each(fn (Issue $issue) => $this->pairs($issue));

        [$exitCode] = $this->runJson('rustybar:demo', ['--fresh' => true]);

        $this->assertSame(0, $exitCode);

        foreach (self::pairTables() as [$table]) {
            $this->assertSame(0, DB::table($table)->whereIn('project_id', $projects)->count(), $table);
        }
    }

    private function pairs(Issue $issue): void
    {
        DB::table('issue_environments')->insertOrIgnore(['project_id' => $issue->project_id, 'issue_id' => $issue->id, 'environment' => 'production']);
        DB::table('issue_releases')->insertOrIgnore(['project_id' => $issue->project_id, 'issue_id' => $issue->id, 'release' => '2026.12.1']);
    }
}
