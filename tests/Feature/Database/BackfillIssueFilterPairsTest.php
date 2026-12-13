<?php

namespace Tests\Feature\Database;

use App\Models\Event;
use App\Models\Issue;
use App\Models\Project;
use Illuminate\Database\Events\QueryExecuted;
use Illuminate\Database\Migrations\Migration;
use Illuminate\Foundation\Testing\RefreshDatabase;
use Illuminate\Support\Facades\DB;
use RuntimeException;
use Tests\TestCase;

/**
 * The migration that writes the pairs of the events from before the pair
 * tables. RefreshDatabase already ran it on an empty database, so each test
 * seeds old events with no pairs and calls up() of the migration directly.
 * The tests run on SQLite and on Postgres.
 */
class BackfillIssueFilterPairsTest extends TestCase
{
    use RefreshDatabase;

    private const MIGRATION = '2026_12_12_000200_backfill_issue_filter_pairs';

    private Project $project;

    protected function setUp(): void
    {
        parent::setUp();

        $this->project = Project::factory()->create();
    }

    public function test_the_migration_runs_outside_a_transaction_and_is_the_ingest_marker(): void
    {
        $this->assertFalse($this->migration()->withinTransaction);
        $this->assertSame(self::MIGRATION, IngestSchemaContractTest::expectedMigration());
    }

    public function test_postgres_gets_its_commit_setting_back(): void
    {
        if (DB::getDriverName() !== 'pgsql') {
            $this->markTestSkipped('synchronous_commit is a Postgres setting.');
        }

        $this->migration()->up();

        $this->assertSame('on', DB::selectOne('SHOW synchronous_commit')->synchronous_commit);
    }

    public function test_old_events_get_their_pairs(): void
    {
        $issue = $this->issue();
        $this->event($issue, 'production', '1.0.0');
        $this->event($issue, 'staging', '1.0.0');
        $this->event($issue, 'production', '1.1.0');
        $other = $this->issue();
        $this->event($other, 'staging', '2.0.0');
        $this->forgetPairs();

        $this->migration()->up();

        $this->assertSame([
            [$issue->id, 'production'], [$issue->id, 'staging'], [$other->id, 'staging'],
        ], $this->pairs('issue_environments'));
        $this->assertSame([
            [$issue->id, '1.0.0'], [$issue->id, '1.1.0'], [$other->id, '2.0.0'],
        ], $this->pairs('issue_releases'));

        foreach (['issue_environments', 'issue_releases'] as $table) {
            $this->assertSame([$this->project->id], DB::table($table)->distinct()->pluck('project_id')->map(fn ($id): int => (int) $id)->all());
        }
    }

    public function test_a_second_run_adds_no_rows(): void
    {
        $issue = $this->issue();
        $this->event($issue, 'production', '1.0.0');
        $this->forgetPairs();

        $this->migration()->up();
        $this->migration()->up();

        $this->assertSame([[$issue->id, 'production']], $this->pairs('issue_environments'));
        $this->assertSame([[$issue->id, '1.0.0']], $this->pairs('issue_releases'));
    }

    public function test_the_first_and_the_last_release_of_the_issue_get_a_pair(): void
    {
        $issue = $this->issue(['first_release' => '0.9.0', 'last_release' => '1.2.0']);
        $this->event($issue, 'production', '1.0.0');
        $this->forgetPairs();

        $this->migration()->up();

        $this->assertSame([[$issue->id, '0.9.0'], [$issue->id, '1.0.0'], [$issue->id, '1.2.0']], $this->pairs('issue_releases'));
    }

    public function test_null_values_write_no_pair(): void
    {
        $issue = $this->issue();
        $this->event($issue, null, null);
        $this->forgetPairs();

        $this->migration()->up();

        $this->assertSame([], $this->pairs('issue_environments'));
        $this->assertSame([], $this->pairs('issue_releases'));
    }

    public function test_the_longest_values_are_copied_as_they_are(): void
    {
        $environment = str_repeat('é', 64);
        $release = str_repeat('r', 199).'é';
        $issue = $this->issue();
        $this->event($issue, $environment, $release);
        $this->forgetPairs();

        $this->migration()->up();

        $this->assertSame([[$issue->id, $environment]], $this->pairs('issue_environments'));
        $this->assertSame([[$issue->id, $release]], $this->pairs('issue_releases'));
    }

    public function test_a_deleted_issue_gets_no_pair_and_does_not_stop_the_run(): void
    {
        $deleted = $this->issue();
        $this->event($deleted, 'production', '1.0.0');
        $kept = $this->issue();
        $this->event($kept, 'staging', '1.1.0');
        $this->forgetPairs();
        $deleted->delete();

        $this->migration()->up();

        $this->assertSame([[$kept->id, 'staging']], $this->pairs('issue_environments'));
        $this->assertSame([[$kept->id, '1.1.0']], $this->pairs('issue_releases'));
    }

    public function test_the_run_reads_more_than_one_chunk(): void
    {
        $issues = $this->manyIssues(450);
        $this->forgetPairs();

        $this->migration()->up();

        $this->assertSame($this->expected($issues, 'environment'), $this->pairs('issue_environments'));
        $this->assertSame($this->expected($issues, 'release'), $this->pairs('issue_releases'));
    }

    public function test_a_run_stopped_after_one_chunk_completes_on_the_next_run(): void
    {
        $issues = $this->manyIssues(450);
        $this->forgetPairs();
        $stop = true;
        $inserts = 0;

        // The second insert into issue_environments is the first write of
        // chunk 2 (200 issues for each chunk).
        DB::listen(function (QueryExecuted $query) use (&$stop, &$inserts): void {
            if ($stop && preg_match('/^insert .*into "issue_environments"/', $query->sql) === 1 && ++$inserts === 2) {
                throw new RuntimeException('The run stops in chunk 2.');
            }
        });

        try {
            $this->migration()->up();
            $this->fail('The run did not stop.');
        } catch (RuntimeException $exception) {
            $this->assertSame('The run stops in chunk 2.', $exception->getMessage());
        }

        $written = count($this->pairs('issue_environments'));
        $this->assertGreaterThan(0, $written);
        $this->assertLessThan(count($this->expected($issues, 'environment')), $written);

        $stop = false;
        $this->migration()->up();

        $this->assertSame($this->expected($issues, 'environment'), $this->pairs('issue_environments'));
        $this->assertSame($this->expected($issues, 'release'), $this->pairs('issue_releases'));
    }

    /**
     * A new instance of the migration.
     */
    private function migration(): Migration
    {
        return require database_path('migrations/'.self::MIGRATION.'.php');
    }

    /**
     * @param  array<string, mixed>  $attributes
     */
    private function issue(array $attributes = []): Issue
    {
        return Issue::factory()->for($this->project)->create($attributes + ['first_release' => null, 'last_release' => null]);
    }

    private function event(Issue $issue, ?string $environment, ?string $release): void
    {
        Event::factory()->for($issue)->create(['environment' => $environment, 'release' => $release]);
    }

    /**
     * Issues with one event each in their own environment and release. Each
     * tenth issue has a second event in the environment "canary".
     *
     * @return list<array{id: int, environment: list<string>, release: list<string>}>
     */
    private function manyIssues(int $count): array
    {
        $issues = [];

        foreach (range(1, $count) as $n) {
            $id = (int) DB::table('issues')->insertGetId([
                'project_id' => $this->project->id,
                'fingerprint' => hash('sha256', "issue {$n}"),
                'grouping_version' => 1,
                'title' => "Issue {$n}",
                'level' => 'error',
                'status' => 'unresolved',
                'first_seen' => now(),
                'last_seen' => now(),
                'times_seen' => 1,
                'users_seen' => 0,
            ]);
            $environments = $n % 10 === 0 ? ['canary', 'env-'.($n % 3)] : ['env-'.($n % 3)];
            $issues[] = ['id' => $id, 'environment' => $environments, 'release' => ["1.0.{$n}"]];
        }

        // One stored event is the template of the raw rows.
        $template = Event::factory()->for(Issue::query()->findOrFail($issues[0]['id']))->create();
        $row = (array) DB::table('events')->where('id', $template->id)->first();
        unset($row['id']);
        $template->delete();
        $rows = [];

        foreach ($issues as $issue) {
            foreach ($issue['environment'] as $environment) {
                $rows[] = ['issue_id' => $issue['id'], 'event_id' => fake()->uuid(), 'environment' => $environment, 'release' => $issue['release'][0]] + $row;
            }
        }

        foreach (array_chunk($rows, 50) as $chunk) {
            DB::table('events')->insert($chunk);
        }

        return $issues;
    }

    /**
     * @param  list<array{id: int, environment: list<string>, release: list<string>}>  $issues
     * @return list<array{0: int, 1: string}>
     */
    private function expected(array $issues, string $column): array
    {
        $pairs = [];

        foreach ($issues as $issue) {
            foreach ($issue[$column] as $value) {
                $pairs[] = [$issue['id'], $value];
            }
        }

        return $pairs;
    }

    /**
     * The state of an install from before the pair tables: events with no
     * pairs.
     */
    private function forgetPairs(): void
    {
        DB::table('issue_environments')->delete();
        DB::table('issue_releases')->delete();
    }

    /**
     * @return list<array{0: int, 1: string}>
     */
    private function pairs(string $table): array
    {
        $column = $table === 'issue_environments' ? 'environment' : 'release';

        return DB::table($table)
            ->orderBy('issue_id')
            ->orderBy($column)
            ->get()
            ->map(fn (object $row): array => [(int) $row->issue_id, $row->{$column}])
            ->all();
    }
}
