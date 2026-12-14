<?php

namespace Tests\Feature\Issues;

use App\Enums\IssueStatus;
use App\Models\Issue;
use App\Models\IssueActivity;
use App\Models\Organization;
use App\Models\Project;
use App\Models\User;
use Illuminate\Database\Eloquent\Collection;
use Illuminate\Database\Events\QueryExecuted;
use Illuminate\Foundation\Testing\RefreshDatabase;
use Illuminate\Support\Carbon;
use Illuminate\Support\Facades\DB;
use Illuminate\Support\Facades\Gate;
use Tests\Concerns\CreatesWorkspace;
use Tests\TestCase;

/**
 * The bulk endpoint of the issue list sends the fields of IssueStateChange
 * with at most 100 ids of the current page. ChangeIssueState changes each
 * issue in one transaction. Ids of another project are ignored. The
 * activity rows go in with one insert statement.
 */
class BulkIssueStateTest extends TestCase
{
    use CreatesWorkspace;
    use RefreshDatabase;

    private User $user;

    private Project $project;

    /** @var Collection<int, Issue> */
    private Collection $issues;

    protected function setUp(): void
    {
        parent::setUp();

        Carbon::setTestNow('2026-12-11 10:00:00');
        [$this->user, $this->project] = $this->workspace(Organization::ROLE_MEMBER);
        $this->issues = Issue::factory()->for($this->project)->count(3)->create(['last_release' => '2026.12.3']);
    }

    private function url(): string
    {
        return "/projects/{$this->project->id}/issues/bulk";
    }

    /** @return list<string> */
    private function activityTypes(): array
    {
        return IssueActivity::query()->orderBy('id')->pluck('type')->all();
    }

    /**
     * Runs $action and returns the SQL of each query that matches $pattern.
     *
     * @return list<string>
     */
    private function queries(string $pattern, callable $action): array
    {
        $queries = [];

        DB::listen(function (QueryExecuted $query) use (&$queries, $pattern): void {
            if (preg_match($pattern, $query->sql) === 1) {
                $queries[] = $query->sql;
            }
        });

        $action();

        return $queries;
    }

    public function test_bulk_resolves_the_issues_of_the_project_and_ignores_the_ids_of_another_project(): void
    {
        $foreign = Issue::factory()->create();

        $this->actingAs($this->user)->post($this->url(), ['ids' => [...$this->issues->modelKeys(), $foreign->id], 'status' => 'resolved'])
            ->assertRedirect()
            ->assertSessionHasNoErrors()
            ->assertInertiaFlash('toast', ['type' => 'success', 'message' => '3 issues resolved.']);

        foreach ($this->issues as $issue) {
            $this->assertSame(IssueStatus::Resolved, $issue->fresh()->status);
            $this->assertSame(['resolved'], $issue->activity()->pluck('type')->all());
        }

        $this->assertSame(IssueStatus::Unresolved, $foreign->fresh()->status);
        $this->assertSame(0, $foreign->activity()->count());
    }

    public function test_bulk_mutes_unresolves_assigns_and_removes_the_assignee(): void
    {
        $colleague = $this->memberOf($this->project->organization);

        $this->actingAs($this->user)->post($this->url(), ['ids' => $this->issues->modelKeys(), 'status' => 'muted', 'muted_until' => '2026-12-12T10:00:00Z'])
            ->assertInertiaFlash('toast.message', '3 issues muted.');
        $this->assertSame(3, Issue::query()->where('status', 'muted')->whereNotNull('muted_until')->count());

        $this->actingAs($this->user)->post($this->url(), ['ids' => $this->issues->modelKeys(), 'status' => 'unresolved'])
            ->assertInertiaFlash('toast.message', '3 issues unresolved.');
        $this->assertSame(3, Issue::query()->where('status', 'unresolved')->whereNull('muted_until')->count());

        $this->actingAs($this->user)->post($this->url(), ['ids' => $this->issues->modelKeys(), 'assignee_id' => $colleague->id])
            ->assertInertiaFlash('toast.message', '3 issues assigned.');
        $this->assertSame(3, Issue::query()->where('assigned_user_id', $colleague->id)->count());

        $this->actingAs($this->user)->post($this->url(), ['ids' => [$this->issues->modelKeys()[0]], 'assignee_id' => null])
            ->assertInertiaFlash('toast.message', 'Assignee removed from 1 issue.');
        $this->assertSame(2, Issue::query()->where('assigned_user_id', $colleague->id)->count());
    }

    public function test_the_change_is_one_transaction(): void
    {
        $noRelease = Issue::factory()->for($this->project)->create(['last_release' => null]);

        $this->actingAs($this->user)->post($this->url(), ['ids' => [...$this->issues->modelKeys(), $noRelease->id], 'status' => 'resolved', 'in_next_release' => true])
            ->assertSessionHasErrors('in_next_release');

        $this->assertSame(0, Issue::query()->where('status', 'resolved')->count());
        $this->assertSame([], $this->activityTypes());
    }

    public function test_the_request_takes_1_to_100_integer_ids(): void
    {
        $hundred = [...$this->issues->modelKeys(), ...range(1_000_001, 1_000_097)];
        $refused = [[[], 'ids'], [null, 'ids'], [[...$hundred, 1_000_098], 'ids'], [[1, 'abc'], 'ids.1'], [[1, 1.5], 'ids.1'], [[1, [1]], 'ids.1']];

        foreach ($refused as [$ids, $error]) {
            $this->actingAs($this->user)->post($this->url(), ['ids' => $ids, 'status' => 'resolved'])->assertSessionHasErrors($error);
        }
        $this->assertSame([], $this->activityTypes());

        $this->actingAs($this->user)->post($this->url(), ['ids' => $hundred, 'status' => 'resolved'])
            ->assertSessionHasNoErrors()
            ->assertInertiaFlash('toast.message', '3 issues resolved.');
    }

    public function test_a_duplicate_id_changes_the_issue_one_time(): void
    {
        $id = $this->issues->modelKeys()[0];

        $this->actingAs($this->user)->post($this->url(), ['ids' => [$id, $id, (string) $id], 'status' => 'resolved'])
            ->assertInertiaFlash('toast.message', '1 issue resolved.');

        $this->assertSame(['resolved'], $this->activityTypes());
    }

    public function test_the_old_verbs_are_refused(): void
    {
        $this->actingAs($this->user)->post($this->url(), ['ids' => $this->issues->modelKeys(), 'action' => 'resolve'])
            ->assertSessionHasErrors('status');
        $this->actingAs($this->user)->post($this->url(), ['ids' => $this->issues->modelKeys(), 'status' => 'resolve'])
            ->assertSessionHasErrors('status');

        $this->assertSame(0, Issue::query()->where('status', 'resolved')->count());
    }

    public function test_the_activity_rows_go_in_with_one_insert(): void
    {
        $inserts = $this->queries('/^insert into "issue_activity"/i', fn () => $this->actingAs($this->user)
            ->post($this->url(), ['ids' => $this->issues->modelKeys(), 'status' => 'resolved'])
            ->assertSessionHasNoErrors());

        $this->assertCount(1, $inserts);
        $this->assertSame(['resolved', 'resolved', 'resolved'], $this->activityTypes());
        $this->assertSame(3, IssueActivity::query()->where('user_id', $this->user->id)->whereNotNull('created_at')->count());
    }

    /**
     * The real deadlock with the ingest is not tested. This test checks
     * that the rows are locked in the order of their id. SQLite has no row
     * lock, so the FOR UPDATE part runs only on Postgres.
     */
    public function test_the_lock_takes_the_rows_in_the_order_of_their_id(): void
    {
        $ids = array_reverse($this->issues->modelKeys());

        $selects = $this->queries('/^select .* from "issues" where .*"id" in/i', fn () => $this->actingAs($this->user)
            ->post($this->url(), ['ids' => $ids, 'status' => 'resolved'])
            ->assertSessionHasNoErrors());

        $this->assertStringContainsString('"project_id" = ?', $selects[0]);
        $this->assertStringContainsString('order by "id" asc', $selects[0]);

        if (DB::getDriverName() === 'pgsql') {
            $this->assertStringEndsWith('order by "id" asc for update', $selects[0]);
        }
    }

    public function test_a_member_who_cannot_change_issues_gets_403_and_nothing_changes(): void
    {
        // The web has no read-only role yet. A role with no `update` ability
        // stands in for it.
        Gate::before(fn (User $user, string $ability, array $arguments): ?bool => $ability === 'update' && ($arguments[0] ?? null) instanceof Issue ? false : null);

        $this->actingAs($this->user)->post($this->url(), ['ids' => $this->issues->modelKeys(), 'status' => 'resolved'])->assertForbidden();

        $this->assertSame(0, Issue::query()->where('status', 'resolved')->count());
        $this->assertSame([], $this->activityTypes());
    }

    public function test_a_user_of_another_organization_gets_404(): void
    {
        $this->actingAs(User::factory()->create())->post($this->url(), ['ids' => $this->issues->modelKeys(), 'status' => 'resolved'])->assertNotFound();

        $this->assertSame(0, Issue::query()->where('status', 'resolved')->count());
    }

    public function test_a_non_member_assignee_is_refused_and_nothing_changes(): void
    {
        $stranger = User::factory()->create();

        $this->actingAs($this->user)->post($this->url(), ['ids' => $this->issues->modelKeys(), 'assignee_id' => $stranger->id])
            ->assertSessionHasErrors('assignee_id');

        $this->assertSame(0, Issue::query()->whereNotNull('assigned_user_id')->count());
        $this->assertSame([], $this->activityTypes());
    }

    public function test_an_issue_and_an_assignee_of_another_organization_change_nothing(): void
    {
        [$foreignUser, $foreignProject] = $this->workspace();
        $foreignIssue = Issue::factory()->for($foreignProject)->create();

        $this->actingAs($this->user)->post($this->url(), ['ids' => [...$this->issues->modelKeys(), $foreignIssue->id], 'assignee_id' => $foreignUser->id])
            ->assertSessionHasErrors('assignee_id');

        $this->assertNull($foreignIssue->fresh()->assigned_user_id);
        $this->assertSame(IssueStatus::Unresolved, $foreignIssue->fresh()->status);
        $this->assertSame(0, Issue::query()->whereNotNull('assigned_user_id')->count());
        $this->assertSame([], $this->activityTypes());
    }
}
