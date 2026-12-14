<?php

namespace Tests\Feature\Dashboard;

use App\Enums\IssueStatus;
use App\Models\Event;
use App\Models\Issue;
use App\Models\Organization;
use App\Models\Project;
use App\Models\User;
use Database\Factories\EventFactory;
use Illuminate\Foundation\Testing\RefreshDatabase;
use Illuminate\Support\Facades\Gate;
use Inertia\Testing\AssertableInertia as Assert;
use Tests\Concerns\CreatesWorkspace;
use Tests\TestCase;

class IssuePagesTest extends TestCase
{
    use CreatesWorkspace;
    use RefreshDatabase;

    public function test_the_issue_list_with_the_default_filters(): void
    {
        [$user, $project] = $this->workspace(Organization::ROLE_MEMBER);
        Issue::factory()->for($project)->create(['title' => 'Open one', 'assigned_user_id' => $user->id]);
        Issue::factory()->for($project)->resolved()->create(['title' => 'Fixed one']);
        $project->environments()->forceCreate(['name' => 'production']);
        $project->releases()->create(['version' => '2026.12.1']);

        $this->actingAs($user)->get("/projects/{$project->id}/issues")
            ->assertOk()
            ->assertInertia(fn (Assert $page) => $page
                ->component('issues/Index')
                ->where('filters.status', 'unresolved')
                ->has('issues.data', 1)
                ->where('issues.data.0.title', 'Open one')
                ->where('issues.data.0.assignee.name', $user->name)
                ->has('issues.data.0.sparkline', 24)
                ->where('workspace.project.id', $project->id)
                ->loadDeferredProps(fn (Assert $reload) => $reload
                    ->where('statusCounts', ['unresolved' => 1, 'resolved' => 1, 'muted' => 0])
                    ->where('filters_options', ['environments' => ['production'], 'releases' => ['2026.12.1']])
                    ->has('members', 1)
                    ->where('issues_total', 1)));
    }

    public function test_the_issue_list_filters_come_from_the_query(): void
    {
        [$user, $project] = $this->workspace();
        Issue::factory()->for($project)->resolved()->create(['title' => 'Invoice mailer broke']);
        Issue::factory()->for($project)->resolved()->create(['title' => 'Other', 'culprit' => 'app.js']);

        $this->actingAs($user)->get("/projects/{$project->id}/issues?status=resolved&query=invoice&sort=events")
            ->assertInertia(fn (Assert $page) => $page
                ->where('filters.status', 'resolved')
                ->where('filters.query', 'invoice')
                ->where('filters.sort', 'events')
                ->has('issues.data', 1));
    }

    public function test_a_bad_filter_redirects_to_the_default_list_with_a_notice(): void
    {
        [$user, $project] = $this->workspace();

        $this->actingAs($user)->get("/projects/{$project->id}/issues?status=closed")
            ->assertRedirect("/projects/{$project->id}/issues")
            ->assertInertiaFlash('toast.type', 'warning')
            ->assertInertiaFlash('toast.message', 'The status filter is not valid. The list shows the unresolved issues.');

        $this->actingAs($user)->get("/projects/{$project->id}/issues?level[]=error&level[]=loud")
            ->assertRedirect("/projects/{$project->id}/issues")
            ->assertInertiaFlash('toast.message', 'The level filter is not valid. The list shows the unresolved issues.');
    }

    public function test_the_issue_page_with_the_latest_and_a_selected_event(): void
    {
        [$user, $project] = $this->workspace();
        $issue = Issue::factory()->for($project)->create();
        $older = Event::factory()->for($issue)->fixture('php-laravel-queue-job')->create();
        $latest = Event::factory()->for($issue)->create();

        $this->actingAs($user)->get("/projects/{$project->id}/issues/{$issue->id}")
            ->assertOk()
            ->assertInertia(fn (Assert $page) => $page
                ->component('issues/Show')
                ->where('detail.event.event_id', $latest->event_id)
                ->where('detail.navigation.older', $older->event_id)
                ->where('can.update', true)
                ->missing('activity')
                ->where('members', [['id' => $user->id, 'name' => $user->name]])
                ->missing('counts')
                ->missing('chart')
                ->loadDeferredProps('chart', fn (Assert $reload) => $reload
                    ->has('chart.hours', 24)
                    ->has('chart.days', 14)));

        $this->actingAs($user)->get("/projects/{$project->id}/issues/{$issue->id}?event={$older->event_id}")
            ->assertOk()
            ->assertInertia(fn (Assert $page) => $page
                ->where('detail.event.event_id', $older->event_id)
                ->where('detail.laravel.kind', 'queue_job')
                ->where('detail.exceptions.0.frames.0.function', 'App\\Services\\InvoiceMailer::send')
                ->missing('detail.frames'));

        $this->actingAs($user)->get("/projects/{$project->id}/issues/{$issue->id}?event=00000000-0000-4000-8000-000000000000")
            ->assertNotFound();
    }

    /**
     * The page polls the counts with a partial reload. The reload runs only
     * the counts query, not the event, the trace or the tag summary.
     */
    public function test_a_poll_reloads_only_the_counts(): void
    {
        [$user, $project] = $this->workspace();
        $issue = Issue::factory()->for($project)->create(['times_seen' => 3, 'users_seen' => 1]);
        $event = Event::factory()->for($issue)->create();
        $page = "/projects/{$project->id}/issues/{$issue->id}?event={$event->event_id}";

        $issue->forceFill(['times_seen' => 7, 'users_seen' => 2, 'last_seen' => '2026-12-13 10:00:00'])->save();
        $counts = ['times_seen' => 7, 'users_seen' => 2, 'last_seen' => '2026-12-13T10:00:00Z'];

        $abilities = [];
        Gate::before(function (User $user, string $ability) use (&$abilities): ?bool {
            $abilities[] = $ability;

            return null;
        });

        $this->actingAs($user)->get($page)
            ->assertInertia(function (Assert $page) use ($counts, &$abilities): void {
                $page->where('detail.issue.times_seen', 7)
                    ->where('detail.issue.users_seen', 2)
                    ->where('detail.issue.last_seen', $counts['last_seen'])
                    ->where('can.update', true)
                    ->missing('counts');

                $abilities = [];
                $page->reloadOnly('counts', fn (Assert $reload) => $reload
                    ->where('counts', $counts)
                    ->missing('detail')
                    ->missing('members')
                    ->missing('can'));

                // The poll checks no ability for the `can` prop.
                $this->assertNotContains('update', $abilities);
            });
    }

    public function test_an_issue_of_another_project_answers_404(): void
    {
        [$user, $project] = $this->workspace();
        $other = Issue::factory()->for(Project::factory()->for($project->organization))->create();

        $this->actingAs($user)->get("/projects/{$project->id}/issues/{$other->id}")->assertNotFound();
    }

    public function test_the_status_actions(): void
    {
        [$user, $project] = $this->workspace(Organization::ROLE_MEMBER);
        $issue = Issue::factory()->for($project)->create(['last_release' => '2.0.0']);
        $url = "/projects/{$project->id}/issues/{$issue->id}/status";

        $this->actingAs($user)->post($url, ['status' => 'resolved', 'in_next_release' => true])->assertRedirect();
        $this->assertSame('2.0.0', $issue->fresh()->resolved_in_release);

        $this->actingAs($user)->post($url, ['status' => 'unresolved'])->assertRedirect();
        $this->assertSame(IssueStatus::Unresolved, $issue->fresh()->status);

        $this->actingAs($user)->post($url, ['status' => 'muted', 'muted_until' => now()->addDay()->toIso8601String()])->assertRedirect();
        $this->assertSame(IssueStatus::Muted, $issue->fresh()->status);
        $this->assertNotNull($issue->fresh()->muted_until);

        $this->actingAs($user)->post($url, ['status' => 'resolved'])->assertRedirect();
        $this->assertSame(IssueStatus::Resolved, $issue->fresh()->status);

        $this->actingAs($user)->post($url, ['status' => 'deleted'])->assertSessionHasErrors('status');
        $this->assertSame(4, $issue->activity()->count());
    }

    public function test_resolve_in_the_next_release_needs_a_release(): void
    {
        [$user, $project] = $this->workspace();
        $issue = Issue::factory()->for($project)->create(['last_release' => null]);

        $this->actingAs($user)->post("/projects/{$project->id}/issues/{$issue->id}/status", ['status' => 'resolved', 'in_next_release' => true])
            ->assertSessionHasErrors('in_next_release');
    }

    public function test_assign_and_comment(): void
    {
        [$user, $project, $organization] = $this->workspace(Organization::ROLE_MEMBER);
        $colleague = $this->memberOf($organization);
        $issue = Issue::factory()->for($project)->create();

        $this->actingAs($user)->post("/projects/{$project->id}/issues/{$issue->id}/assignee", ['assignee_id' => $colleague->id])->assertRedirect();
        $this->assertSame($colleague->id, $issue->fresh()->assigned_user_id);

        $this->actingAs($user)->post("/projects/{$project->id}/issues/{$issue->id}/assignee", ['assignee_id' => 999999])->assertSessionHasErrors('assignee_id');

        $this->actingAs($user)->post("/projects/{$project->id}/issues/{$issue->id}/comments", ['body' => 'Look at the import job.'])->assertRedirect();
        $this->assertSame('Look at the import job.', $issue->comments()->sole()->body);
        $this->assertSame(['assigned'], $issue->activity()->where('type', '!=', 'commented')->pluck('type')->all());
    }

    public function test_a_large_payload_keeps_the_issue_page_fast(): void
    {
        [$user, $project] = $this->workspace();
        $issue = Issue::factory()->for($project)->create();
        $event = EventFactory::loadFixture('php-laravel-queue-job');

        // About 1 MiB: 250 frames with large local variables, 100 breadcrumbs.
        $frame = $event['exception']['values'][0]['stacktrace']['frames'][3];
        $frame['vars'] = ['payload' => str_repeat('x', 3200)];
        $event['exception']['values'][0]['stacktrace']['frames'] = array_fill(0, 250, $frame);
        $event['breadcrumbs'] = array_fill(0, 100, $event['breadcrumbs'][0]);
        $large = Event::factory()->for($issue)->create(['payload' => $event]);
        Event::factory()->for($issue)->count(50)->create();
        $this->assertGreaterThan(900_000, $large->payload_size);

        $start = microtime(true);
        $this->actingAs($user)->get("/projects/{$project->id}/issues/{$issue->id}?event={$large->event_id}")->assertOk();
        $milliseconds = (microtime(true) - $start) * 1000;

        $this->assertLessThan(1500, $milliseconds, "The issue page took {$milliseconds} ms.");
    }
}
