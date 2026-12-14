<?php

namespace Tests\Feature\Issues;

use App\Models\Issue;
use App\Models\Organization;
use App\Models\Project;
use App\Models\User;
use App\Support\IssueDetail;
use Illuminate\Database\Events\QueryExecuted;
use Illuminate\Foundation\Testing\RefreshDatabase;
use Illuminate\Support\Facades\DB;
use Inertia\Testing\AssertableInertia as Assert;
use PHPUnit\Framework\Attributes\DataProvider;
use RuntimeException;
use Tests\Concerns\CreatesWorkspace;
use Tests\TestCase;

/**
 * The issue list sends the rows first. The status counts, the filter options,
 * the members and the total come in deferred props, and a partial reload runs
 * only the queries of the props that it asks for.
 */
class IssueListPropsTest extends TestCase
{
    use CreatesWorkspace;
    use RefreshDatabase;

    private const DEFERRED = ['filters_options', 'issues_total', 'members', 'statusCounts'];

    public function test_the_first_response_has_the_rows_and_defers_the_rest(): void
    {
        [$user, $project] = $this->workspace();
        Issue::factory()->for($project)->resolved()->create(['resolved_in_release' => '2026.12.1']);
        Issue::factory()->for($project)->create(['status' => 'muted', 'muted_until' => '2030-01-01 10:00:00']);

        $response = $this->actingAs($user)->get("/projects/{$project->id}/issues?status=all")
            ->assertInertia(fn (Assert $page) => $page
                ->where('issues.meta.total', null)
                ->missingAll(self::DEFERRED)
                ->has('as_of')
                ->missing('fresh')
                // A row has the state that the bulk undo needs.
                ->where('issues.data', fn ($rows): bool => collect($rows)->pluck('resolved_in_release')->contains('2026.12.1')
                    && collect($rows)->pluck('muted_until')->contains('2030-01-01T10:00:00Z')));

        $deferred = collect($response->viewData('page')['deferredProps'])->flatten()->sort()->values()->all();
        $this->assertSame(self::DEFERRED, $deferred);
    }

    public function test_the_page_says_if_the_user_can_change_the_issues(): void
    {
        [$user, $project] = $this->workspace(Organization::ROLE_MEMBER);

        // The bulk bar shows only for a user who can change the issues.
        $this->actingAs($user)->get("/projects/{$project->id}/issues")
            ->assertInertia(fn (Assert $page) => $page->where('can', ['update' => true]));
    }

    public function test_the_deferred_props_hold_the_counts_the_options_the_members_and_the_total(): void
    {
        [$user, $project, $organization] = $this->workspace(Organization::ROLE_MEMBER);
        $this->memberOf($organization, Organization::ROLE_OWNER);
        Issue::factory()->for($project)->count(2)->create();
        Issue::factory()->for($project)->resolved()->create();
        $project->environments()->forceCreate(['name' => 'production']);
        $project->releases()->create(['version' => '2026.12.1']);

        $this->actingAs($user)->get("/projects/{$project->id}/issues")
            ->assertInertia(fn (Assert $page) => $page->loadDeferredProps(fn (Assert $reload) => $reload
                ->where('statusCounts', ['unresolved' => 2, 'resolved' => 1, 'muted' => 0])
                ->where('filters_options', ['environments' => ['production'], 'releases' => ['2026.12.1']])
                ->has('members', 2)
                ->has('members.0', fn (Assert $member) => $member->hasAll(['id', 'name'])->missing('email'))
                ->where('issues_total', 2)));
    }

    public function test_the_total_is_cached_for_30_seconds_for_each_filter_set(): void
    {
        [$user, $project] = $this->workspace();
        Issue::factory()->for($project)->create(['title' => 'Checkout failed']);
        $url = "/projects/{$project->id}/issues";

        $this->assertSame(1, $this->total($user, $url));
        Issue::factory()->for($project)->create(['title' => 'Zebra import failed']);

        // The same filters get the cached total. The sort and the page do not change it.
        $this->assertSame(1, $this->total($user, "{$url}?sort=events&page=2"));
        // Other filters get their own total.
        $this->assertSame(1, $this->total($user, "{$url}?query=zebra"));

        $this->travel(31)->seconds();
        $this->assertSame(2, $this->total($user, $url));
    }

    public function test_each_project_has_its_own_total_and_a_state_change_counts_again(): void
    {
        [$user, $project, $organization] = $this->workspace();
        $other = Project::factory()->for($organization)->create();
        $issue = Issue::factory()->for($project)->create();
        Issue::factory()->for($other)->count(2)->create();

        $this->assertSame(1, $this->total($user, "/projects/{$project->id}/issues"));
        $this->assertSame(2, $this->total($user, "/projects/{$other->id}/issues"));

        // The bulk resolve of the user changes the total at once, inside the 30 seconds.
        $this->actingAs($user)->post("/projects/{$project->id}/issues/bulk", ['ids' => [$issue->id], 'status' => 'resolved'])->assertRedirect();
        $this->assertSame(0, $this->total($user, "/projects/{$project->id}/issues"));
        $this->assertSame(2, $this->total($user, "/projects/{$other->id}/issues"));
    }

    public function test_the_active_release_and_environment_stay_in_the_options(): void
    {
        [$user, $project] = $this->workspace();
        $project->environments()->forceCreate(['name' => 'production']);
        $project->environments()->forceCreate(['name' => 'staging', 'is_hidden' => true]);
        $project->releases()->create(['version' => '2025.01.0']);

        foreach (range(1, 50) as $number) {
            $project->releases()->create(['version' => "2026.12.{$number}"]);
        }

        // The release is older than the newest 50 and the environment is hidden.
        $this->actingAs($user)->get("/projects/{$project->id}/issues?release=2025.01.0&environment=staging")
            ->assertInertia(fn (Assert $page) => $page
                ->where('filters.release', '2025.01.0')
                ->loadDeferredProps(fn (Assert $reload) => $reload
                    ->where('filters_options.environments', ['production', 'staging'])
                    ->has('filters_options.releases', 51)
                    ->where('filters_options.releases.50', '2025.01.0')));

        $this->actingAs($user)->get("/projects/{$project->id}/issues")
            ->assertInertia(fn (Assert $page) => $page->loadDeferredProps(fn (Assert $reload) => $reload
                ->where('filters_options.environments', ['production'])
                ->has('filters_options.releases', 50)));
    }

    /**
     * @return array<string, array{list<string>, list<string>}>
     */
    public static function partialReloads(): array
    {
        return [
            'the rows' => [['issues', 'filters'], ['list']],
            'the status counts' => [['statusCounts'], ['statusCounts']],
            'the total' => [['issues_total'], ['total']],
            'the options and the members' => [['filters_options', 'members'], ['options', 'members']],
            'the fresh count' => [['fresh'], ['fresh']],
            // The page load runs no deferred prop and no `fresh` count.
            'the first response' => [[], ['list']],
        ];
    }

    /**
     * @param  list<string>  $only
     * @param  list<string>  $expected
     */
    #[DataProvider('partialReloads')]
    public function test_a_partial_reload_runs_only_the_queries_of_its_props(array $only, array $expected): void
    {
        [$user, $project] = $this->workspace();
        Issue::factory()->for($project)->create(['title' => 'Checkout failed']);
        // `since` is in the URL of every case, so each case proves that only a reload of `fresh` counts.
        $url = "/projects/{$project->id}/issues?query=checkout&since=".IssueDetail::time(now()->subMinute());
        $version = $this->actingAs($user)->get($url)->viewData('page')['version'];

        $queries = [];
        DB::listen(function (QueryExecuted $query) use (&$queries): void {
            $queries[] = strtolower($query->sql);
        });

        $headers = ['X-Inertia' => 'true', 'X-Inertia-Version' => (string) $version];

        if ($only !== []) {
            $headers += ['X-Inertia-Partial-Component' => 'issues/Index', 'X-Inertia-Partial-Data' => implode(',', $only)];
        }

        $this->actingAs($user)->get($url, $headers)->assertOk()->assertJsonPath('component', 'issues/Index');

        $ran = array_keys(array_filter(self::shapes(), fn (callable $shape): bool => array_filter($queries, $shape) !== []));
        $this->assertEqualsCanonicalizing($expected, $ran);
    }

    /**
     * @return array<string, array{string, string}>
     */
    public static function failingDeferredProps(): array
    {
        return [
            'the status counts' => ['statusCounts', 'statusCounts'],
            'the total' => ['issues_total', 'total'],
            'the options' => ['filters_options', 'options'],
            'the members' => ['members', 'members'],
        ];
    }

    #[DataProvider('failingDeferredProps')]
    public function test_a_deferred_prop_that_fails_is_rescued_and_the_other_props_load(string $prop, string $shape): void
    {
        [$user, $project] = $this->workspace();
        Issue::factory()->for($project)->create();
        $url = "/projects/{$project->id}/issues";
        $version = $this->actingAs($user)->get($url)->viewData('page')['version'];

        $fails = self::shapes()[$shape];
        DB::beforeExecuting(function (string $sql) use ($fails): void {
            if ($fails(strtolower($sql))) {
                throw new RuntimeException('The test stops this query.');
            }
        });

        $response = $this->actingAs($user)->get($url, [
            'X-Inertia' => 'true',
            'X-Inertia-Version' => (string) $version,
            'X-Inertia-Partial-Component' => 'issues/Index',
            'X-Inertia-Partial-Data' => implode(',', self::DEFERRED),
        ])->assertOk()
            ->assertJsonPath('rescuedProps', [$prop])
            ->assertJsonMissingPath("props.{$prop}");

        foreach (array_diff(self::DEFERRED, [$prop]) as $other) {
            $response->assertJsonPath("props.{$other}", fn ($value): bool => $value !== null);
        }
    }

    /**
     * Each prop is found by the shape of its SQL. This proves that a partial
     * reload runs no query of another prop. A harmless rewrite of the SQL,
     * for example a new alias, can break the match. Then update the shapes.
     *
     * @return array<string, callable(string): bool>
     */
    private static function shapes(): array
    {
        return [
            'list' => fn (string $sql): bool => str_contains($sql, 'from "issues"') && ! str_contains($sql, 'count('),
            'statusCounts' => fn (string $sql): bool => str_contains($sql, 'from "issues"') && str_contains($sql, 'group by "status"'),
            'total' => fn (string $sql): bool => str_starts_with($sql, 'select count(*) as "aggregate" from "issues"'),
            'fresh' => fn (string $sql): bool => str_contains($sql, 'from (select 1 from "issues"') && str_contains($sql, 'limit 101'),
            'options' => fn (string $sql): bool => str_contains($sql, 'from "environments"') || str_contains($sql, 'from "releases"'),
            'members' => fn (string $sql): bool => str_contains($sql, 'from "users" where exists'),
        ];
    }

    private function total(User $user, string $url): int
    {
        $total = null;
        $this->actingAs($user)->get($url)->assertInertia(function (Assert $page) use (&$total): void {
            $page->loadDeferredProps('total', function (Assert $reload) use (&$total): void {
                $total = $reload->toArray()['props']['issues_total'];
            });
        });

        return $total;
    }
}
