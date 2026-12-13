<?php

namespace Tests\Feature\Database;

use App\Models\Issue;
use App\Models\Project;
use App\Queries\IssueSearch;
use Illuminate\Foundation\Testing\RefreshDatabase;
use Illuminate\Support\Facades\DB;
use Tests\TestCase;

/**
 * The tag filter reads event_tags only through an index with a bound first
 * column. For a common tag, Postgres probes (issue_id, key, value) for each
 * issue of the page. For a rare tag, it reads the matching rows of
 * (project_id, key, value) first. A small table gives a Seq Scan on
 * Postgres, so the test seeds 10,000 issues with 4 tags each, runs ANALYZE,
 * and turns off the Seq Scan inside its transaction. The plans of a seed of
 * 1M issues and 10M tags without that setting are in the PR.
 */
class TagSearchExplainTest extends TestCase
{
    use RefreshDatabase;

    private const ISSUE_INDEX = 'event_tags_issue_id_key_value_index';

    private const PROJECT_INDEX = 'event_tags_project_id_key_value_index';

    private Project $project;

    protected function setUp(): void
    {
        parent::setUp();

        $this->project = Project::factory()->create();
        $this->seedTags(10_000);
    }

    public function test_a_common_tag_probes_the_issue_tag_index_for_each_issue(): void
    {
        $plan = $this->plan(['tag' => ['os:Linux']]);

        $this->assertReadsTagsByIndex($plan, 1);
        $this->assertMatchesRegularExpression('/SEARCH event_tags (EXISTS )?USING (COVERING )?INDEX '.self::ISSUE_INDEX.' \(issue_id=\? AND key=\? AND value=\?\)|Index (Only )?Scan using '.self::ISSUE_INDEX.' on event_tags/', $plan, $plan);

        if (DB::getDriverName() === 'pgsql') {
            $this->assertStringContainsString('Nested Loop Semi Join', $plan, $plan);
            $this->assertStringContainsString('Index Cond: ((issue_id = issues.id)', $plan, $plan);
        }
    }

    public function test_a_rare_tag_reads_the_project_tag_index_on_postgres(): void
    {
        if (DB::getDriverName() !== 'pgsql') {
            $this->markTestSkipped('SQLite probes (issue_id, key, value) for each issue. The common tag test covers it.');
        }

        $plan = $this->plan(['tag' => ['customer:c-7']]);

        $this->assertReadsTagsByIndex($plan, 1);
        $this->assertMatchesRegularExpression('/Index (Only )?Scan using '.self::PROJECT_INDEX.' on event_tags/', $plan, $plan);
    }

    public function test_three_tag_filters_read_the_tags_by_index_for_each_tag(): void
    {
        $plan = $this->plan(['tag' => ['os:Linux', 'browser:Chrome 3', 'server_name:web-1'], 'environment' => 'production']);

        $this->assertReadsTagsByIndex($plan, 3);
    }

    /**
     * Each tag filter reads event_tags one time, through an index with a
     * bound first column, and the plan never reads the events.
     */
    private function assertReadsTagsByIndex(string $plan, int $tags): void
    {
        $this->assertDoesNotMatchRegularExpression('/\bevents\b/', $plan, $plan);

        if (DB::getDriverName() === 'pgsql') {
            $this->assertStringNotContainsString('Seq Scan on event_tags', $plan, $plan);
            $this->assertSame($tags, preg_match_all('/(Index (Only )?Scan|Bitmap Heap Scan)( using \w+)? on event_tags/', $plan), $plan);

            // The first Index Cond after an index scan of event_tags must bind
            // the first column. A cond on key and value only reads the whole index.
            $lines = explode("\n", $plan);

            foreach ($lines as $number => $line) {
                if (preg_match('/(Index (Only )?Scan|Bitmap Index Scan) (using|on) event_tags_/', $line) === 1) {
                    $cond = collect(array_slice($lines, $number + 1))->first(fn (string $next): bool => str_contains($next, 'Index Cond:'));
                    $this->assertMatchesRegularExpression('/Index Cond: \(\((issue_id = issues\.id|project_id = \'\d+\'::bigint)\)/', (string) $cond, $plan);
                }
            }

            return;
        }

        // A new SQLite writes "SEARCH event_tags EXISTS". An older one writes
        // a CORRELATED SCALAR SUBQUERY line above the SEARCH line.
        $this->assertSame($tags, preg_match_all('/SEARCH event_tags (EXISTS )?USING (COVERING )?INDEX \w+ \((issue_id|project_id)=\?/', $plan), $plan);
        $this->assertDoesNotMatchRegularExpression('/SCAN event_tags\b/', $plan, $plan);
    }

    /**
     * Issues with the tags browser (Chrome 0 to Chrome 9), os (Linux or
     * Windows), server_name (web-0 to web-2) and customer (c-0 to c-999, 10
     * issues each). The plan does not read the events, so all the tag rows
     * point to one event.
     */
    private function seedTags(int $count): void
    {
        $event = DB::table('events')->insertGetId([
            'project_id' => $this->project->id,
            'issue_id' => Issue::factory()->for($this->project)->create()->id,
            'event_id' => '9f2c1b8e-0d4a-4c55-9a1e-000000000001',
            'received_at' => now(),
            'level' => 'error',
            'payload' => '',
            'payload_size' => 0,
        ]);

        $rows = [];

        foreach (range(1, $count) as $n) {
            $rows[] = [
                'project_id' => $this->project->id,
                'fingerprint' => hash('sha256', "issue {$n}"),
                'grouping_version' => 1,
                'title' => "Issue {$n}",
                'level' => 'error',
                'status' => $n % 4 === 0 ? 'resolved' : 'unresolved',
                'first_seen' => now(),
                'last_seen' => now()->subMinutes($n),
                'times_seen' => 1,
                'users_seen' => 0,
            ];
        }

        foreach (array_chunk($rows, 500) as $chunk) {
            DB::table('issues')->insert($chunk);
        }

        $ids = DB::table('issues')->where('project_id', $this->project->id)->pluck('id');

        foreach ($ids->chunk(200) as $chunk) {
            DB::table('event_tags')->insert($chunk->flatMap(fn (int $id): array => array_map(
                fn (array $tag): array => ['event_id' => $event, 'project_id' => $this->project->id, 'issue_id' => $id, 'key' => $tag[0], 'value' => $tag[1]],
                [['browser', 'Chrome '.($id % 10)], ['os', $id % 2 === 0 ? 'Linux' : 'Windows'], ['server_name', 'web-'.($id % 3)], ['customer', 'c-'.($id % 1000)]],
            ))->values()->all());
            DB::table('issue_environments')->insert($chunk->map(fn (int $id): array => ['project_id' => $this->project->id, 'issue_id' => $id, 'environment' => 'production'])->values()->all());
        }

        DB::statement('ANALYZE');
    }

    /**
     * The query plan of the first page of the issue list.
     *
     * @param  array<string, mixed>  $filters
     */
    private function plan(array $filters): string
    {
        $query = IssueSearch::make($this->project, $filters)->limit(51)->toBase();

        if (DB::getDriverName() === 'pgsql') {
            DB::statement('SET LOCAL enable_seqscan = off');

            return collect(DB::select('EXPLAIN '.$query->toSql(), $query->getBindings()))->pluck('QUERY PLAN')->implode("\n");
        }

        return collect(DB::select('EXPLAIN QUERY PLAN '.$query->toSql(), $query->getBindings()))->pluck('detail')->implode("\n");
    }
}
