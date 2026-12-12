<?php

namespace Tests\Feature\Issues;

use App\Actions\Issues\ChangeIssueState;
use App\Enums\IssueStatus;
use App\Models\Issue;
use App\Models\Organization;
use App\Models\Project;
use App\Models\User;
use App\Support\IssueStateChange;
use Illuminate\Auth\Access\AuthorizationException;
use Illuminate\Database\Events\QueryExecuted;
use Illuminate\Foundation\Testing\RefreshDatabase;
use Illuminate\Support\Carbon;
use Illuminate\Support\Facades\DB;
use PHPUnit\Framework\Attributes\DataProvider;
use Tests\Concerns\CreatesWorkspace;
use Tests\TestCase;

/**
 * The web status and assignee endpoints change the state of an issue with
 * IssueStateChange and ChangeIssueState. Undo is a plain change that sends
 * only the fields of the first change. Each change writes only the state
 * columns that change. The Rust ingest owns the counters.
 */
class ChangeIssueStateTest extends TestCase
{
    use CreatesWorkspace;
    use RefreshDatabase;

    /**
     * The columns that the Rust ingest owns. Laravel never writes them.
     */
    private const INGEST_COLUMNS = [
        'fingerprint', 'secondary_hash', 'grouping_version', 'title', 'culprit', 'level', 'platform',
        'first_seen', 'last_seen', 'times_seen', 'users_seen', 'first_release', 'last_release',
    ];

    private User $user;

    private Project $project;

    private Organization $organization;

    private Issue $issue;

    protected function setUp(): void
    {
        parent::setUp();

        Carbon::setTestNow('2026-12-11 10:00:00');
        [$this->user, $this->project, $this->organization] = $this->workspace(Organization::ROLE_MEMBER);
        $this->issue = Issue::factory()->for($this->project)->create(['last_release' => '2026.12.3']);
    }

    private function statusUrl(?Issue $issue = null): string
    {
        return "/projects/{$this->project->id}/issues/".($issue ?? $this->issue)->id.'/status';
    }

    private function assigneeUrl(): string
    {
        return "/projects/{$this->project->id}/issues/{$this->issue->id}/assignee";
    }

    /**
     * Runs $action and returns the SET columns of each UPDATE of the issues
     * table.
     *
     * @return list<list<string>>
     */
    private function issueUpdates(callable $action): array
    {
        $updates = [];

        DB::listen(function (QueryExecuted $query) use (&$updates): void {
            if (preg_match('/^update "issues" set (.+) where /i', $query->sql, $match) === 1) {
                preg_match_all('/"(\w+)" = /', $match[1], $columns);
                $updates[] = $columns[1];
            }
        });

        $action();

        return $updates;
    }

    /**
     * @return list<string>
     */
    private function activityTypes(): array
    {
        return $this->issue->activity()->orderBy('id')->pluck('type')->all();
    }

    public function test_the_status_endpoint_resolves_in_the_next_release(): void
    {
        $this->actingAs($this->user)->post($this->statusUrl(), ['status' => 'resolved', 'in_next_release' => true])
            ->assertRedirect()
            ->assertSessionHasNoErrors()
            ->assertInertiaFlash('toast', ['type' => 'success', 'message' => 'Issue resolved in 2026.12.3.']);

        $issue = $this->issue->fresh();
        $this->assertSame(IssueStatus::Resolved, $issue->status);
        $this->assertSame('2026.12.3', $issue->resolved_in_release);
        $this->assertSame(['release' => '2026.12.3'], $issue->activity()->sole()->data);
    }

    public function test_the_next_release_is_one_update_that_reads_the_release_in_the_database(): void
    {
        DB::table('issues')->where('id', $this->issue->id)->update(['last_release' => '2026.12.4']);

        $updates = $this->issueUpdates(fn () => app(ChangeIssueState::class)
            ->handle($this->issue, $this->user, IssueStateChange::from(['status' => 'resolved', 'in_next_release' => true])));

        $this->assertCount(1, $updates);
        $this->assertContains('resolved_in_release', $updates[0]);
        $this->assertSame('2026.12.4', $this->issue->fresh()->resolved_in_release);
    }

    public function test_the_old_web_value_is_refused(): void
    {
        $this->actingAs($this->user)->post($this->statusUrl(), ['status' => 'resolved_next_release'])
            ->assertSessionHasErrors('status');

        $this->assertSame(IssueStatus::Unresolved, $this->issue->fresh()->status);
    }

    public function test_a_release_and_the_next_release_together_are_refused(): void
    {
        $this->actingAs($this->user)
            ->post($this->statusUrl(), ['status' => 'resolved', 'in_release' => '2026.12.3', 'in_next_release' => true])
            ->assertSessionHasErrors(['in_release', 'in_next_release']);

        $this->assertSame([], $this->activityTypes());
    }

    public function test_the_next_release_of_an_issue_with_no_release_is_refused(): void
    {
        $issue = Issue::factory()->for($this->project)->create(['last_release' => null]);

        $this->actingAs($this->user)->post($this->statusUrl($issue), ['status' => 'resolved', 'in_next_release' => true])
            ->assertSessionHasErrors('in_next_release');

        $this->assertSame(IssueStatus::Unresolved, $issue->fresh()->status);
        $this->assertSame(0, $issue->activity()->count());
    }

    public function test_an_expired_mute_end_is_refused(): void
    {
        $this->actingAs($this->user)->post($this->statusUrl(), ['status' => 'muted', 'muted_until' => '2026-12-11T09:00:00Z'])
            ->assertSessionHasErrors('muted_until');

        $this->assertSame(IssueStatus::Unresolved, $this->issue->fresh()->status);
    }

    public function test_mute_until_a_time(): void
    {
        $this->actingAs($this->user)->post($this->statusUrl(), ['status' => 'muted', 'muted_until' => '2026-12-12T10:00:00Z'])
            ->assertSessionHasNoErrors()
            ->assertInertiaFlash('toast.message', 'Issue muted.');

        $this->assertSame('2026-12-12 10:00:00', $this->issue->fresh()->muted_until->format('Y-m-d H:i:s'));
        $this->assertSame(['until' => '2026-12-12T10:00:00Z'], $this->issue->activity()->sole()->data);
    }

    /**
     * @return array<string, array{0: array<string, mixed>}>
     */
    public static function changes(): array
    {
        return [
            'resolve' => [['status' => 'resolved']],
            'resolve in a release' => [['status' => 'resolved', 'in_release' => '2026.12.2']],
            'resolve in the next release' => [['status' => 'resolved', 'in_next_release' => true]],
            'unresolve' => [['status' => 'unresolved']],
            'mute' => [['status' => 'muted', 'muted_until' => '2026-12-12T10:00:00Z']],
            'assign' => [['assignee_id' => 'colleague']],
            'unassign' => [['assignee_id' => null]],
        ];
    }

    /**
     * @param  array<string, mixed>  $input
     */
    #[DataProvider('changes')]
    public function test_laravel_never_writes_an_ingest_column(array $input): void
    {
        $this->issue->forceFill(['status' => IssueStatus::Muted, 'assigned_user_id' => $this->user->id])->save();
        if (($input['assignee_id'] ?? null) === 'colleague') {
            $input['assignee_id'] = $this->memberOf($this->organization)->id;
        }

        $updates = $this->issueUpdates(fn () => $this->actingAs($this->user)
            ->post($this->statusUrl(), $input)->assertSessionHasNoErrors());

        $this->assertNotEmpty($updates);
        foreach ($updates as $columns) {
            $this->assertSame([], array_values(array_intersect($columns, self::INGEST_COLUMNS)), 'The update writes an ingest column.');
        }
    }

    public function test_a_change_writes_only_the_columns_that_change(): void
    {
        $this->issue->forceFill(['assigned_user_id' => $this->user->id])->save();

        $updates = $this->issueUpdates(fn () => $this->actingAs($this->user)
            ->post($this->statusUrl(), ['status' => 'muted'])->assertSessionHasNoErrors());

        $this->assertSame([['status', 'updated_at']], $updates);
    }

    public function test_a_change_that_changes_nothing_writes_nothing(): void
    {
        $updates = $this->issueUpdates(fn () => $this->actingAs($this->user)
            ->post($this->statusUrl(), ['status' => 'unresolved'])->assertSessionHasNoErrors());

        $this->assertSame([], $updates);
        $this->assertSame([], $this->activityTypes());
    }

    public function test_status_and_assignee_in_one_change(): void
    {
        $colleague = $this->memberOf($this->organization);

        $this->actingAs($this->user)->post($this->statusUrl(), ['status' => 'resolved', 'assignee_id' => $colleague->id])
            ->assertSessionHasNoErrors();

        $issue = $this->issue->fresh();
        $this->assertSame(IssueStatus::Resolved, $issue->status);
        $this->assertSame($colleague->id, $issue->assigned_user_id);
        $this->assertSame(['resolved', 'assigned'], $this->activityTypes());
    }

    public function test_an_empty_change_is_refused(): void
    {
        $this->actingAs($this->user)->post($this->statusUrl(), [])->assertSessionHasErrors('status');
    }

    public function test_the_assignee_endpoint_assigns_and_removes(): void
    {
        $colleague = $this->memberOf($this->organization);

        $this->actingAs($this->user)->post($this->assigneeUrl(), ['assignee_id' => $colleague->id])
            ->assertSessionHasNoErrors()
            ->assertInertiaFlash('toast.message', 'Issue assigned.');
        $this->assertSame($colleague->id, $this->issue->fresh()->assigned_user_id);

        $this->actingAs($this->user)->post($this->assigneeUrl(), ['assignee_id' => null])
            ->assertSessionHasNoErrors()
            ->assertInertiaFlash('toast.message', 'Assignee removed.');
        $this->assertNull($this->issue->fresh()->assigned_user_id);

        $this->assertSame(['assigned', 'unassigned'], $this->activityTypes());
        $this->assertSame(['assignee_id' => $colleague->id, 'assignee_name' => $colleague->name], $this->issue->activity()->orderBy('id')->first()->data);
    }

    public function test_a_missing_user_and_a_non_member_get_the_same_error(): void
    {
        $stranger = User::factory()->create();

        $missing = $this->actingAs($this->user)->post($this->assigneeUrl(), ['assignee_id' => 999999])
            ->assertSessionHasErrors('assignee_id');
        $missingError = session('errors')->first('assignee_id');

        $this->actingAs($this->user)->post($this->assigneeUrl(), ['assignee_id' => $stranger->id])
            ->assertSessionHasErrors(['assignee_id' => $missingError]);

        $this->assertNotSame('', $missingError);
        $this->assertNull($this->issue->fresh()->assigned_user_id);
        $this->assertSame([], $this->activityTypes());
        $missing->assertRedirect();
    }

    public function test_a_user_of_another_organization_gets_404(): void
    {
        $stranger = User::factory()->create();

        $this->actingAs($stranger)->post($this->statusUrl(), ['status' => 'resolved'])->assertNotFound();
        $this->actingAs($stranger)->post($this->statusUrl(), ['status' => 'not-a-status'])->assertNotFound();

        $this->assertSame(IssueStatus::Unresolved, $this->issue->fresh()->status);
    }

    public function test_the_action_checks_the_update_ability(): void
    {
        $this->expectException(AuthorizationException::class);

        app(ChangeIssueState::class)->handle($this->issue, User::factory()->create(), IssueStateChange::from(['status' => 'resolved']));
    }

    public function test_the_action_reads_the_state_again_before_it_compares(): void
    {
        $stale = $this->issue->fresh();
        app(ChangeIssueState::class)->handle($this->issue, $this->user, IssueStateChange::from(['status' => 'resolved']));

        app(ChangeIssueState::class)->handle($stale, $this->user, IssueStateChange::from(['status' => 'unresolved']));

        $this->assertSame(IssueStatus::Unresolved, $this->issue->fresh()->status);
        $this->assertSame(['resolved', 'unresolved'], $this->activityTypes());
    }

    public function test_undo_of_the_next_release_clears_the_release(): void
    {
        $this->actingAs($this->user)->post($this->statusUrl(), ['status' => 'resolved', 'in_next_release' => true]);

        $this->actingAs($this->user)->post($this->statusUrl(), ['status' => 'unresolved'])
            ->assertSessionHasNoErrors();

        $issue = $this->issue->fresh();
        $this->assertSame(IssueStatus::Unresolved, $issue->status);
        $this->assertNull($issue->resolved_in_release);
        $this->assertNull($issue->resolved_at);
        $this->assertSame(['resolved_in_release', 'unresolved'], $this->activityTypes());
    }

    public function test_undo_of_a_status_does_not_write_the_assignee(): void
    {
        $colleague = $this->memberOf($this->organization);
        $this->issue->forceFill(['assigned_user_id' => $colleague->id])->save();
        $this->actingAs($this->user)->post($this->statusUrl(), ['status' => 'resolved']);

        $updates = $this->issueUpdates(fn () => $this->actingAs($this->user)
            ->post($this->statusUrl(), ['status' => 'unresolved'])->assertSessionHasNoErrors());

        $this->assertCount(1, $updates);
        $this->assertNotContains('assigned_user_id', $updates[0]);
        $this->assertSame($colleague->id, $this->issue->fresh()->assigned_user_id);
    }

    public function test_undo_of_an_assign_does_not_write_the_status(): void
    {
        $first = $this->memberOf($this->organization);
        $second = $this->memberOf($this->organization);
        $this->issue->forceFill(['assigned_user_id' => $first->id])->save();
        $this->actingAs($this->user)->post($this->assigneeUrl(), ['assignee_id' => $second->id]);

        $updates = $this->issueUpdates(fn () => $this->actingAs($this->user)
            ->post($this->assigneeUrl(), ['assignee_id' => $first->id])->assertSessionHasNoErrors());

        $this->assertSame([['assigned_user_id', 'updated_at']], $updates);
        $this->assertSame($first->id, $this->issue->fresh()->assigned_user_id);
    }

    public function test_undo_after_ingest_regressed_the_issue_keeps_the_regression(): void
    {
        $this->actingAs($this->user)->post($this->statusUrl(), ['status' => 'resolved']);
        DB::table('issues')->where('id', $this->issue->id)->update([
            'status' => 'unresolved',
            'is_regression' => true,
            'regressed_at' => now(),
            'resolved_at' => null,
        ]);

        $this->actingAs($this->user)->post($this->statusUrl(), ['status' => 'unresolved'])->assertSessionHasNoErrors();

        $issue = $this->issue->fresh();
        $this->assertSame(IssueStatus::Unresolved, $issue->status);
        $this->assertTrue($issue->is_regression);
        $this->assertSame(['resolved'], $this->activityTypes());
    }

    public function test_undo_after_another_user_changed_the_status_wins(): void
    {
        $colleague = $this->memberOf($this->organization);
        $this->actingAs($this->user)->post($this->statusUrl(), ['status' => 'resolved']);
        $this->actingAs($colleague)->post($this->statusUrl(), ['status' => 'muted']);

        $this->actingAs($this->user)->post($this->statusUrl(), ['status' => 'unresolved'])->assertSessionHasNoErrors();

        $this->assertSame(IssueStatus::Unresolved, $this->issue->fresh()->status);
        $this->assertSame(['resolved', 'muted', 'unresolved'], $this->activityTypes());
    }

    public function test_undo_of_an_assign_to_a_user_who_left_is_refused(): void
    {
        $leaver = $this->memberOf($this->organization);
        $colleague = $this->memberOf($this->organization);
        $this->issue->forceFill(['assigned_user_id' => $leaver->id])->save();
        $this->actingAs($this->user)->post($this->assigneeUrl(), ['assignee_id' => $colleague->id]);
        $this->organization->users()->detach($leaver);

        $this->actingAs($this->user)->post($this->assigneeUrl(), ['assignee_id' => $leaver->id])
            ->assertSessionHasErrors('assignee_id');

        $this->assertSame($colleague->id, $this->issue->fresh()->assigned_user_id);
        $this->assertSame(['assigned'], $this->activityTypes());
    }
}
