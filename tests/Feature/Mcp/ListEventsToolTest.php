<?php

namespace Tests\Feature\Mcp;

use App\Mcp\Servers\RustybarServer;
use App\Mcp\Tools\ListEventsTool;
use App\Models\Event;
use App\Models\Issue;
use App\Models\Project;
use App\Models\User;
use Illuminate\Database\Events\QueryExecuted;
use Illuminate\Foundation\Testing\RefreshDatabase;
use Illuminate\Support\Carbon;
use Illuminate\Support\Facades\DB;
use Laravel\Mcp\Server\Testing\TestResponse;
use Tests\Concerns\CreatesOwner;
use Tests\TestCase;

/**
 * list-events pages by keyset on (received_at, id), newest first. The page
 * query selects the named columns, and one more query reads the payload of
 * the returned rows only, for the message.
 */
class ListEventsToolTest extends TestCase
{
    use CreatesOwner, RefreshDatabase;

    private User $owner;

    private Project $project;

    private Issue $issue;

    protected function setUp(): void
    {
        parent::setUp();
        $this->owner = $this->createOwner();
        $this->project = $this->firstProject();
        $this->issue = Issue::factory()->create(['project_id' => $this->project->id]);
    }

    /**
     * @param  array<string, mixed>  $attributes
     */
    private function events(int $count, array $attributes = []): void
    {
        Event::factory()->count($count)->create($attributes + [
            'issue_id' => $this->issue->id,
            'project_id' => $this->project->id,
            'received_at' => Carbon::parse('2026-12-11 10:00:00'),
        ]);
    }

    private function pair(string $table, string $column, string $value): void
    {
        DB::table($table)->insert(['project_id' => $this->project->id, 'issue_id' => $this->issue->id, $column => $value]);
    }

    /**
     * @param  array<string, mixed>  $arguments
     */
    private function callTool(array $arguments = []): TestResponse
    {
        $token = $this->owner->createToken('agent', ['*'])->accessToken;

        return RustybarServer::actingAs($this->owner->withAccessToken($token))
            ->tool(ListEventsTool::class, $arguments + ['issue_id' => $this->issue->id]);
    }

    /**
     * @param  array<string, mixed>  $arguments
     * @return array<string, mixed>
     */
    private function page(array $arguments = []): array
    {
        $raw = (fn () => $this->response->toArray())->call($this->callTool($arguments));

        return json_decode($raw['result']['content'][0]['text'], true);
    }

    /**
     * Runs one call and records its queries.
     *
     * @param  array<string, mixed>  $arguments
     * @return array{0: array<string, mixed>, 1: list<QueryExecuted>}
     */
    private function pageWithQueries(array $arguments = []): array
    {
        $queries = [];
        DB::listen(function (QueryExecuted $query) use (&$queries): void {
            $queries[] = $query;
        });

        $page = $this->page($arguments);
        DB::getEventDispatcher()->forget(QueryExecuted::class);

        return [$page, $queries];
    }

    /**
     * @param  list<QueryExecuted>  $queries
     * @return list<QueryExecuted>
     */
    private static function eventQueries(array $queries): array
    {
        return array_values(array_filter($queries, fn (QueryExecuted $query): bool => preg_match('/from ["`]?events["`]?/i', $query->sql) === 1));
    }

    public function test_it_pages_through_events_with_the_same_receive_time_with_no_duplicate_and_no_gap(): void
    {
        $this->events(120);
        $expected = Event::query()->orderByDesc('received_at')->orderByDesc('id')->pluck('event_id')->all();
        $seen = [];
        $cursor = null;
        $sizes = [];

        do {
            $page = $this->page(['per_page' => 50] + ($cursor === null ? [] : ['cursor' => $cursor]));
            $sizes[] = count($page['data']);
            $seen = [...$seen, ...array_column($page['data'], 'event_id')];
            $cursor = $page['meta']['next_cursor'];

            // New events arrive while the client pages, as on a noisy issue.
            $this->events(7);
        } while ($cursor !== null && count($sizes) < 10);

        $this->assertSame([50, 50, 20], $sizes);
        $this->assertSame($expected, $seen);
    }

    public function test_the_cursor_is_an_opaque_signed_string(): void
    {
        $this->events(3);

        $first = $this->page(['per_page' => 2]);
        $cursor = $first['meta']['next_cursor'];

        $this->assertIsString($cursor);
        $this->assertFalse(ctype_digit($cursor));
        $this->assertNull($first['meta']['total']);

        $second = $this->page(['per_page' => 2, 'cursor' => $cursor]);
        $this->assertCount(1, $second['data']);
        $this->assertIsString($second['meta']['prev_cursor']);

        $this->callTool(['cursor' => '2'])->assertSee('invalid_arguments');
        $this->callTool(['cursor' => 'x'.$cursor])->assertSee('invalid_arguments');
    }

    public function test_the_page_size_is_at_most_50(): void
    {
        $this->events(51);

        $this->assertCount(50, $this->page(['per_page' => 50])['data']);
        $this->assertSame(25, $this->page()['meta']['per_page']);

        $this->callTool(['per_page' => 51])->assertSee('invalid_arguments');
        $this->callTool(['per_page' => 0])->assertSee('invalid_arguments');
    }

    public function test_one_call_runs_a_fixed_number_of_queries_and_reads_the_payload_of_the_returned_rows_only(): void
    {
        $this->events(3);
        [$small, $smallQueries] = $this->pageWithQueries(['per_page' => 2]);

        $this->events(60);
        [$large, $largeQueries] = $this->pageWithQueries(['per_page' => 50]);

        $this->assertCount(2, $small['data']);
        $this->assertCount(50, $large['data']);
        $this->assertSame(count($smallQueries), count($largeQueries));

        foreach ([[$smallQueries, 2], [$largeQueries, 50]] as [$queries, $returned]) {
            $events = self::eventQueries($queries);
            $this->assertCount(2, $events);

            [$list, $payload] = $events;
            $this->assertStringNotContainsString('payload', $list->sql);
            $this->assertStringNotContainsString('*', $list->sql);
            $this->assertStringContainsString('payload', $payload->sql);
            $this->assertCount($returned, $payload->bindings);
        }
    }

    /**
     * The keyset query of page 2 reads the index (issue_id, received_at) in
     * time order and stops at the limit. On Postgres, a small table gets a
     * Seq Scan, so the test copies one event 10,000 times, one second apart,
     * runs ANALYZE, and turns off the Seq Scan in this transaction only.
     */
    public function test_the_keyset_query_reads_the_issue_time_index_in_order(): void
    {
        $this->events(1);
        $pgsql = DB::getDriverName() === 'pgsql';
        [$eventId, $receivedAt] = $pgsql
            ? ['md5(n.i::text)::uuid', "e.received_at - n.i * interval '1 second'"]
            : ["printf('%08x-0000-4000-8000-000000000000', n.i)", "datetime(e.received_at, '-' || n.i || ' seconds')"];
        DB::statement("INSERT INTO events (project_id, issue_id, event_id, received_at, occurred_at, environment, release, level, platform, user_id, payload, payload_size)
            WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < 10000)
            SELECT e.project_id, e.issue_id, {$eventId}, {$receivedAt}, e.occurred_at, e.environment, e.release, e.level, e.platform, e.user_id, e.payload, e.payload_size
            FROM n CROSS JOIN (SELECT * FROM events LIMIT 1) e");

        if ($pgsql) {
            DB::statement('ANALYZE events');
            DB::statement('SET LOCAL enable_seqscan = off');
        }

        $cursor = $this->page(['per_page' => 2])['meta']['next_cursor'];
        [, $queries] = $this->pageWithQueries(['per_page' => 2, 'cursor' => $cursor]);
        $list = self::eventQueries($queries)[0];

        $plan = collect(DB::select(($pgsql ? 'EXPLAIN ' : 'EXPLAIN QUERY PLAN ').$list->sql, $list->bindings))
            ->map(fn (object $row): string => (string) ($row->{'QUERY PLAN'} ?? $row->detail))
            ->implode("\n");

        if ($pgsql) {
            $this->assertStringContainsString('Index Scan Backward using events_issue_id_received_at_index', $plan);
            $this->assertDoesNotMatchRegularExpression('/^\s*(->\s*)?Sort\s+\(cost|Bitmap|Seq Scan/m', $plan);
        } else {
            $this->assertStringContainsString('SEARCH events USING INDEX events_issue_id_received_at_index', $plan);
            $this->assertStringNotContainsString('USE TEMP B-TREE FOR ORDER BY', $plan);
        }
    }

    public function test_the_message_comes_from_the_payload(): void
    {
        $this->events(1);

        $this->assertSame('RuntimeException: Invoice 1042 has no customer email.', $this->page()['data'][0]['message']);
    }

    public function test_a_filter_with_no_pair_returns_an_empty_page_with_no_event_query(): void
    {
        $this->events(3);
        $this->pair('issue_environments', 'environment', 'production');
        $this->pair('issue_releases', 'release', '2026.12.1');

        foreach ([['environment' => 'staging'], ['release' => '2026.12.9'], ['environment' => 'production', 'release' => '2026.12.9']] as $filter) {
            [$page, $queries] = $this->pageWithQueries($filter);

            $this->assertSame([], $page['data']);
            $this->assertNull($page['meta']['next_cursor']);
            $this->assertNull($page['meta']['prev_cursor']);
            $this->assertSame([], self::eventQueries($queries));
        }
    }

    public function test_a_filter_with_a_pair_returns_the_matching_events(): void
    {
        $this->events(2, ['environment' => 'production', 'release' => '2026.12.1']);
        $this->events(3, ['environment' => 'staging', 'release' => '2026.12.2']);
        $this->pair('issue_environments', 'environment', 'production');
        $this->pair('issue_environments', 'environment', 'staging');
        $this->pair('issue_releases', 'release', '2026.12.1');
        $this->pair('issue_releases', 'release', '2026.12.2');

        $this->assertCount(3, $this->page(['environment' => 'staging'])['data']);
        $this->assertCount(2, $this->page(['release' => '2026.12.1'])['data']);
        $this->assertSame([], $this->page(['environment' => 'staging', 'release' => '2026.12.1'])['data']);
        $this->assertCount(2, $this->page(['environment' => 'production', 'release' => '2026.12.1'])['data']);
    }
}
