<?php

namespace Tests\Feature\Issues;

use App\Models\Event;
use App\Models\Issue;
use App\Models\Organization;
use App\Models\Project;
use App\Models\User;
use App\Queries\FreshIssueCount;
use Illuminate\Database\Events\QueryExecuted;
use Illuminate\Foundation\Testing\RefreshDatabase;
use Illuminate\Support\Carbon;
use Illuminate\Support\Facades\DB;
use Illuminate\Testing\TestResponse;
use Inertia\Testing\AssertableInertia as Assert;
use PHPUnit\Framework\Attributes\DataProvider;
use Symfony\Component\HttpFoundation\Response;
use Tests\Concerns\CreatesWorkspace;
use Tests\TestCase;

/**
 * The issue list gives the server time `as_of`. The client sends it back
 * as `since` in a partial reload of the `fresh` prop, and `fresh` counts
 * the issues of the current filters that got an event after that time.
 */
class FreshIssuesPropTest extends TestCase
{
    use CreatesWorkspace;
    use RefreshDatabase;

    private const NOW = '2026-12-13 10:00:00';

    private const NOW_ISO = '2026-12-13T10:00:00Z';

    private User $user;

    private Project $project;

    private Organization $organization;

    private ?string $version = null;

    protected function setUp(): void
    {
        parent::setUp();

        $this->travelTo(Carbon::parse(self::NOW, 'UTC'));
        [$this->user, $this->project, $this->organization] = $this->workspace();
    }

    public function test_one_new_event_after_as_of_gives_fresh_1(): void
    {
        $issue = Issue::factory()->for($this->project)->create();

        $asOf = null;
        $this->actingAs($this->user)->get($this->url())
            ->assertInertia(function (Assert $page) use (&$asOf): void {
                // `fresh` runs only when a partial reload asks for it.
                $page->where('as_of', self::NOW_ISO)->missing('fresh');
                $asOf = $page->toArray()['props']['as_of'];
            });

        $this->assertSame(0, $this->freshCount("since={$asOf}"));

        $this->travel(5)->seconds();
        $issue->forceFill(['last_seen' => now()])->save();

        $this->assertSame(1, $this->freshCount("since={$asOf}"));
    }

    /**
     * @return array<string, array{string}>
     */
    public static function invalidSince(): array
    {
        return [
            'absent' => [''],
            'empty' => ['since='],
            'not a time' => ['since=yesterday'],
            'a list' => ['since[]=2026-12-13T09:00:00Z'],
            'no zone' => ['since=2026-12-13T09:00:00'],
            'a bad date' => ['since=2026-13-45T09:00:00Z'],
        ];
    }

    #[DataProvider('invalidSince')]
    public function test_fresh_is_0_and_runs_no_count_without_a_valid_since(string $since): void
    {
        Issue::factory()->for($this->project)->create();

        $queries = $this->recordQueries(fn () => $this->assertSame(0, $this->freshCount($since)));

        $this->assertSame([], array_values(array_filter($queries, fn (string $sql): bool => str_contains($sql, 'from "issues"'))));
    }

    public function test_an_issue_last_seen_at_since_is_not_counted(): void
    {
        // On SQLite, last_seen is the text "2026-12-13 10:00:00" and as_of
        // has a T and a Z. The bound timestamp makes them compare as times.
        Issue::factory()->for($this->project)->create(['last_seen' => self::NOW]);
        $this->assertSame(0, $this->freshCount('since='.self::NOW_ISO));

        Issue::factory()->for($this->project)->create(['last_seen' => '2026-12-13 10:00:01']);
        $this->assertSame(1, $this->freshCount('since='.self::NOW_ISO));
    }

    /**
     * @return array<string, array{string, string}>
     */
    public static function clampedSince(): array
    {
        return [
            '24 hours back is kept' => ['2026-12-12T10:00:00Z', '2026-12-12 10:00:00'],
            '24 hours and 1 second back is clamped' => ['2026-12-12T09:59:59Z', '2026-12-12 10:00:00'],
            'a week back is clamped' => ['2026-12-06T10:00:00Z', '2026-12-12 10:00:00'],
            'the future is clamped to now' => ['2026-12-13T11:00:00Z', self::NOW],
        ];
    }

    #[DataProvider('clampedSince')]
    public function test_since_is_clamped_to_at_most_24_hours_back_and_not_after_now(string $since, string $bound): void
    {
        $bindings = [];
        DB::listen(function (QueryExecuted $query) use (&$bindings): void {
            if (str_contains($query->sql, '"last_seen" >')) {
                $bindings = $query->connection->prepareBindings($query->bindings);
            }
        });

        $this->freshCount("since={$since}");

        $this->assertContains($bound, $bindings);
    }

    public function test_the_clamp_hides_issues_older_than_24_hours(): void
    {
        Issue::factory()->for($this->project)->create(['last_seen' => '2026-12-12 09:00:00']);
        Issue::factory()->for($this->project)->create(['last_seen' => '2026-12-12 11:00:00']);
        // An issue that the ingest saw after now, for example by clock skew.
        Issue::factory()->for($this->project)->create(['last_seen' => '2026-12-13 10:30:00']);

        $this->assertSame(2, $this->freshCount('since=2026-12-01T00:00:00Z'));
        $this->assertSame(1, $this->freshCount('since=2026-12-13T10:15:00Z'));
    }

    public function test_the_count_stops_at_101(): void
    {
        $since = 'since=2026-12-13T09:00:00Z';
        Issue::factory()->for($this->project)->count(100)->create();
        $this->assertSame(100, $this->freshCount($since));

        Issue::factory()->for($this->project)->create();
        $this->assertSame(101, $this->freshCount($since));

        Issue::factory()->for($this->project)->create();
        $this->assertSame(101, $this->freshCount($since));
        $this->assertSame(101, FreshIssueCount::LIMIT);
    }

    public function test_fresh_counts_only_the_issues_of_the_active_filters(): void
    {
        $chrome = Issue::factory()->for($this->project)->create(['title' => 'Checkout failed', 'level' => 'warning']);
        // The event factory also writes the environment and release pairs.
        $event = Event::factory()->for($chrome)->create(['environment' => 'production', 'release' => '2026.12.2']);
        DB::table('event_tags')->insert(['event_id' => $event->id, 'project_id' => $this->project->id, 'issue_id' => $chrome->id, 'key' => 'browser', 'value' => 'Chrome']);

        Issue::factory()->for($this->project)->create(['title' => 'Import failed']);
        Issue::factory()->for($this->project)->resolved()->create();
        Issue::factory()->for($this->project)->muted()->create();
        Issue::factory()->for(Project::factory()->for($this->organization))->count(2)->create();

        $since = 'since=2026-12-13T09:00:00Z';
        $this->assertSame(2, $this->freshCount($since));
        $this->assertSame(1, $this->freshCount("{$since}&status=resolved"));
        $this->assertSame(1, $this->freshCount("{$since}&status=muted"));
        $this->assertSame(4, $this->freshCount("{$since}&status=all"));
        $this->assertSame(1, $this->freshCount("{$since}&level=warning"));
        $this->assertSame(1, $this->freshCount("{$since}&environment=production"));
        $this->assertSame(1, $this->freshCount("{$since}&release=2026.12.2"));
        $this->assertSame(1, $this->freshCount("{$since}&tag[]=browser:Chrome"));
        $this->assertSame(0, $this->freshCount("{$since}&tag[]=browser:Firefox"));
        $this->assertSame(1, $this->freshCount("{$since}&query=checkout"));
        $this->assertSame(0, $this->freshCount("{$since}&query=checkout&status=resolved"));
    }

    public function test_the_count_lists_each_status_binds_the_project_and_stops_at_101(): void
    {
        $queries = $this->recordQueries(fn () => $this->freshCount('since=2026-12-13T09:00:00Z&status=all&environment=production&tag[]=browser:Chrome'));
        $counts = array_values(array_filter($queries, fn (string $sql): bool => str_contains($sql, 'from "issues"')));

        $this->assertCount(1, $counts);
        $sql = $counts[0];
        // "all" is an explicit list, so the index (project_id, status,
        // last_seen) reads one range for each status.
        $this->assertStringContainsString('"issues"."status" in (?, ?, ?)', $sql);
        $this->assertStringContainsString('"issues"."last_seen" > ?', $sql);
        $this->assertStringContainsString('limit 101', $sql);
        $this->assertStringNotContainsString('order by', $sql);
        // Each EXISTS probe binds the project, so the leading index column is bound.
        $this->assertStringContainsString('"event_tags"."project_id" = ?', $sql);
        $this->assertStringContainsString('"issue_environments"."project_id" = ?', $sql);
    }

    public function test_the_fresh_reload_allows_60_requests_a_minute_for_each_user(): void
    {
        foreach (range(1, 60) as $request) {
            $this->fresh($this->user, 'since='.self::NOW_ISO)->assertOk();
        }

        $this->fresh($this->user, 'since='.self::NOW_ISO)->assertTooManyRequests();

        // The list itself and another user are not blocked.
        $this->actingAs($this->user)->get($this->url())->assertOk();
        $other = $this->memberOf($this->organization);
        $this->fresh($other, 'since='.self::NOW_ISO)->assertOk();

        $this->travel(61)->seconds();
        $this->fresh($this->user, 'since='.self::NOW_ISO)->assertOk();
    }

    public function test_a_member_reads_fresh_and_a_user_of_another_organization_gets_404(): void
    {
        Issue::factory()->for($this->project)->create(['last_seen' => '2026-12-13 09:30:00']);

        $member = $this->memberOf($this->organization);
        $this->fresh($member, 'since=2026-12-13T09:00:00Z')->assertOk()->assertJsonPath('props.fresh', 1);

        [$stranger] = $this->workspace();
        $this->fresh($stranger, 'since=2026-12-13T09:00:00Z')->assertNotFound();
    }

    private function url(string $query = ''): string
    {
        return "/projects/{$this->project->id}/issues".($query === '' ? '' : "?{$query}");
    }

    private function freshCount(string $query): int
    {
        return $this->fresh($this->user, $query)->assertOk()->json('props.fresh');
    }

    /**
     * @return TestResponse<Response>
     */
    private function fresh(User $user, string $query): TestResponse
    {
        return $this->actingAs($user)->get($this->url($query), [
            'X-Inertia' => 'true',
            'X-Inertia-Version' => $this->version(),
            'X-Inertia-Partial-Component' => 'issues/Index',
            'X-Inertia-Partial-Data' => 'fresh',
        ]);
    }

    private function version(): string
    {
        return $this->version ??= (string) $this->actingAs($this->user)->get($this->url())->viewData('page')['version'];
    }

    /**
     * @return list<string>
     */
    private function recordQueries(callable $callback): array
    {
        // The first page load that reads the Inertia version runs the list query.
        $this->version();
        $queries = [];
        DB::listen(function (QueryExecuted $query) use (&$queries): void {
            $queries[] = strtolower($query->sql);
        });

        $callback();

        return $queries;
    }
}
