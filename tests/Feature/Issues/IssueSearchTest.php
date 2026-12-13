<?php

namespace Tests\Feature\Issues;

use App\Enums\IssueStatus;
use App\Enums\Level;
use App\Models\Event;
use App\Models\Issue;
use App\Models\Project;
use App\Queries\IssueSearch;
use Illuminate\Foundation\Testing\RefreshDatabase;
use Illuminate\Support\Facades\DB;
use Illuminate\Validation\ValidationException;
use PHPUnit\Framework\Attributes\DataProvider;
use Tests\TestCase;

class IssueSearchTest extends TestCase
{
    use RefreshDatabase;

    private Project $project;

    protected function setUp(): void
    {
        parent::setUp();

        $this->project = Project::factory()->create();
    }

    /**
     * @param  array<string, mixed>  $filters
     * @return list<string>
     */
    private function titles(array $filters): array
    {
        return IssueSearch::make($this->project, $filters)->pluck('title')->all();
    }

    public function test_the_default_is_the_unresolved_issues_of_the_project_by_last_seen(): void
    {
        Issue::factory()->for($this->project)->create(['title' => 'Older', 'last_seen' => now()->subHour()]);
        Issue::factory()->for($this->project)->create(['title' => 'Newer', 'last_seen' => now()]);
        Issue::factory()->for($this->project)->resolved()->create(['title' => 'Resolved']);
        Issue::factory()->create(['title' => 'Other project']);

        $this->assertSame(['Newer', 'Older'], $this->titles([]));
    }

    public function test_the_status_filter(): void
    {
        Issue::factory()->for($this->project)->create(['title' => 'Open']);
        Issue::factory()->for($this->project)->resolved()->create(['title' => 'Fixed']);
        Issue::factory()->for($this->project)->muted()->create(['title' => 'Quiet']);

        $this->assertSame(['Fixed'], $this->titles(['status' => 'resolved']));
        $this->assertSame(['Quiet'], $this->titles(['status' => 'muted']));
        $this->assertEqualsCanonicalizing(['Open', 'Fixed', 'Quiet'], $this->titles(['status' => 'all']));
    }

    public function test_the_level_filter_takes_one_level_or_a_list(): void
    {
        Issue::factory()->for($this->project)->create(['title' => 'Fatal', 'level' => Level::Fatal]);
        Issue::factory()->for($this->project)->create(['title' => 'Warning', 'level' => Level::Warning]);
        Issue::factory()->for($this->project)->create(['title' => 'Info', 'level' => Level::Info]);

        $this->assertSame(['Warning'], $this->titles(['level' => 'warning']));
        $this->assertEqualsCanonicalizing(['Fatal', 'Info'], $this->titles(['level' => ['fatal', 'info']]));
    }

    public function test_the_environment_and_release_filters_read_the_events(): void
    {
        $production = Issue::factory()->for($this->project)->create(['title' => 'In production']);
        $staging = Issue::factory()->for($this->project)->create(['title' => 'In staging']);
        Event::factory()->for($production)->create(['environment' => 'production', 'release' => '1.0.0']);
        Event::factory()->for($staging)->create(['environment' => 'staging', 'release' => '1.1.0']);
        Event::factory()->for($staging)->create(['environment' => 'production', 'release' => '1.1.0']);

        $this->assertEqualsCanonicalizing(['In production', 'In staging'], $this->titles(['environment' => 'production']));
        $this->assertSame(['In staging'], $this->titles(['environment' => 'staging']));
        $this->assertSame(['In production'], $this->titles(['release' => '1.0.0']));
        $this->assertSame(['In staging'], $this->titles(['environment' => 'production', 'release' => '1.1.0']));
    }

    public function test_the_environment_and_release_filters_read_the_pair_tables(): void
    {
        $issue = Issue::factory()->for($this->project)->create(['title' => 'Events deleted by retention']);
        Issue::factory()->for($this->project)->create(['title' => 'No pairs']);
        DB::table('issue_environments')->insert(['project_id' => $this->project->id, 'issue_id' => $issue->id, 'environment' => 'production']);
        DB::table('issue_releases')->insert(['project_id' => $this->project->id, 'issue_id' => $issue->id, 'release' => '1.0.0']);

        $this->assertSame(['Events deleted by retention'], $this->titles(['environment' => 'production']));
        $this->assertSame(['Events deleted by retention'], $this->titles(['release' => '1.0.0']));
        $this->assertSame(['Events deleted by retention'], $this->titles(['environment' => 'production', 'release' => '1.0.0']));
        $this->assertSame([], $this->titles(['environment' => 'staging']));
        $this->assertSame([], $this->titles(['environment' => 'production', 'release' => '1.1.0']));
    }

    /**
     * The filters must probe a pair index and must not read events. A small
     * table gives a Seq Scan on Postgres, so the test seeds 10,000 pairs, runs
     * ANALYZE, and turns off the Seq Scan inside its transaction. The plan of
     * a 200,000 issue seed without that setting is in the PR.
     */
    public function test_the_filters_probe_the_pair_index_and_not_the_events(): void
    {
        $this->seedPairs(10_000);

        foreach (['environment' => 'issue_environments', 'release' => 'issue_releases'] as $filter => $table) {
            $plan = $this->plan([$filter => $filter === 'environment' ? 'env-3' : '1.0.3']);

            $this->assertDoesNotMatchRegularExpression('/\bevents\b/', $plan, $plan);

            if (DB::getDriverName() === 'pgsql') {
                $this->assertStringNotContainsString("Seq Scan on {$table}", $plan, $plan);
                $this->assertMatchesRegularExpression("/Index (Only )?Scan using {$table}_\w+ on {$table}/", $plan, $plan);
            } else {
                $this->assertMatchesRegularExpression("/SEARCH {$table} (EXISTS )?USING (COVERING )?INDEX \\w+/", $plan, $plan);
                $this->assertDoesNotMatchRegularExpression("/SCAN {$table}\b/", $plan, $plan);
            }
        }
    }

    public function test_the_text_query_matches_the_title_and_the_culprit_with_any_case(): void
    {
        Issue::factory()->for($this->project)->create(['title' => 'RuntimeException: Invoice has no email', 'culprit' => 'App\\Jobs\\Mail::handle']);
        Issue::factory()->for($this->project)->create(['title' => 'TypeError: x is undefined', 'culprit' => 'app/checkout.js in pay']);
        Issue::factory()->for($this->project)->create(['title' => 'Progress 100% done', 'culprit' => null]);

        $this->assertSame(['RuntimeException: Invoice has no email'], $this->titles(['query' => 'invoice']));
        $this->assertSame(['TypeError: x is undefined'], $this->titles(['query' => 'CHECKOUT']));
        $this->assertSame(['Progress 100% done'], $this->titles(['query' => '100%']));
        $this->assertSame([], $this->titles(['query' => '_one']));
    }

    public function test_the_text_query_reads_backslash_and_exclamation_mark_as_text(): void
    {
        Issue::factory()->for($this->project)->create(['title' => 'Disk full!', 'culprit' => 'App\\Jobs\\Mail::handle']);
        Issue::factory()->for($this->project)->create(['title' => 'Disk full', 'culprit' => 'x!ay']);

        $this->assertSame(['Disk full!'], $this->titles(['query' => 'full!']));
        $this->assertSame(['Disk full!'], $this->titles(['query' => 'app\\jobs\\']));
        $this->assertSame(['Disk full'], $this->titles(['query' => 'x!a']));
        $this->assertSame([], $this->titles(['query' => 'x!_y']));
        $this->assertSame([], $this->titles(['query' => '!%']));
    }

    public function test_the_sort_options(): void
    {
        Issue::factory()->for($this->project)->create(['title' => 'A', 'first_seen' => now()->subDays(3), 'last_seen' => now()->subHour(), 'times_seen' => 5, 'users_seen' => 9]);
        Issue::factory()->for($this->project)->create(['title' => 'B', 'first_seen' => now()->subDay(), 'last_seen' => now()->subHours(2), 'times_seen' => 50, 'users_seen' => 1]);
        Issue::factory()->for($this->project)->create(['title' => 'C', 'first_seen' => now()->subDays(2), 'last_seen' => now(), 'times_seen' => 7, 'users_seen' => 3]);

        $this->assertSame(['C', 'A', 'B'], $this->titles(['sort' => 'last_seen']));
        $this->assertSame(['B', 'C', 'A'], $this->titles(['sort' => 'first_seen']));
        $this->assertSame(['B', 'C', 'A'], $this->titles(['sort' => 'events']));
        $this->assertSame(['A', 'C', 'B'], $this->titles(['sort' => 'users']));
    }

    public function test_empty_values_are_no_filter(): void
    {
        Issue::factory()->for($this->project)->create(['title' => 'Open']);

        $this->assertSame(['Open'], $this->titles(['level' => '', 'environment' => null, 'release' => '', 'query' => '  ', 'sort' => '']));
    }

    /**
     * @return array<string, array{0: array<string, mixed>}>
     */
    public static function badFilters(): array
    {
        return [
            'status' => [['status' => 'closed']],
            'level' => [['level' => 'critical']],
            'sort' => [['sort' => 'title']],
            'query type' => [['query' => ['a']]],
        ];
    }

    /**
     * @param  array<string, mixed>  $filters
     */
    #[DataProvider('badFilters')]
    public function test_a_bad_filter_value_is_a_validation_error(array $filters): void
    {
        $this->expectException(ValidationException::class);

        IssueSearch::make($this->project, $filters);
    }

    public function test_the_statuses_are_the_enum_values(): void
    {
        $this->assertSame(['unresolved', 'resolved', 'muted', 'all'], IssueSearch::STATUSES);
        $this->assertSame(array_column(IssueStatus::cases(), 'value'), array_slice(IssueSearch::STATUSES, 0, 3));
    }

    /**
     * The issues env-0 to env-9 and 1.0.0 to 1.0.9, one pair of each kind for
     * each issue.
     */
    private function seedPairs(int $count): void
    {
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

        foreach ($ids->chunk(500) as $chunk) {
            DB::table('issue_environments')->insert($chunk->map(fn ($id): array => ['project_id' => $this->project->id, 'issue_id' => $id, 'environment' => 'env-'.($id % 10)])->values()->all());
            DB::table('issue_releases')->insert($chunk->map(fn ($id): array => ['project_id' => $this->project->id, 'issue_id' => $id, 'release' => '1.0.'.($id % 10)])->values()->all());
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
        $query = IssueSearch::make($this->project, $filters)->limit(25)->toBase();

        if (DB::getDriverName() === 'pgsql') {
            DB::statement('SET LOCAL enable_seqscan = off');

            return collect(DB::select('EXPLAIN '.$query->toSql(), $query->getBindings()))->pluck('QUERY PLAN')->implode("\n");
        }

        return collect(DB::select('EXPLAIN QUERY PLAN '.$query->toSql(), $query->getBindings()))->pluck('detail')->implode("\n");
    }
}
