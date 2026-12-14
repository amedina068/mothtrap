<?php

namespace Tests\Feature\Api;

use App\Enums\IssueStatus;
use App\Models\Event;
use App\Models\Issue;
use App\Models\Organization;
use App\Models\Project;
use Illuminate\Foundation\Testing\RefreshDatabase;
use Laravel\Sanctum\Sanctum;
use Tests\Concerns\CreatesWorkspace;
use Tests\TestCase;

class ApiTest extends TestCase
{
    use CreatesWorkspace;
    use RefreshDatabase;

    public function test_a_request_with_no_token_gets_401(): void
    {
        $this->getJson('/api/v1/projects')->assertUnauthorized()->assertJsonPath('message', 'Unauthenticated.');
    }

    public function test_a_real_bearer_token_works(): void
    {
        [$user, $project] = $this->workspace();
        $token = $user->createToken('agent', ['projects:read'])->plainTextToken;

        $this->withToken($token)->getJson('/api/v1/projects')->assertOk()->assertJsonPath('data.0.id', $project->id);
        $this->withToken($token)->getJson("/api/v1/projects/{$project->id}/issues")->assertForbidden()
            ->assertJsonPath('message', 'This token does not have the issues:read ability.');
    }

    public function test_a_token_with_no_abilities_list_keeps_full_access(): void
    {
        [$user, $project] = $this->workspace();

        $user->tokens()->create(['name' => 'null list', 'token' => hash('sha256', 'null-list-token'), 'abilities' => null]);
        $this->withToken($user->tokens()->where('name', 'null list')->value('id').'|null-list-token')
            ->getJson("/api/v1/projects/{$project->id}/issues")->assertOk();
        $this->app['auth']->forgetGuards();

        foreach ([[], ['*']] as $abilities) {
            $token = $user->createToken('old', $abilities)->plainTextToken;

            $this->withToken($token)->getJson("/api/v1/projects/{$project->id}/issues")->assertOk();
            $this->app['auth']->forgetGuards();
        }
    }

    public function test_the_projects(): void
    {
        [$user, $project] = $this->workspace();
        Project::factory()->create();
        Sanctum::actingAs($user, ['projects:read']);

        $this->getJson('/api/v1/projects')->assertOk()->assertJsonCount(1, 'data')->assertJsonPath('data.0.name', 'Checkout');
        $this->getJson("/api/v1/projects/{$project->id}")->assertOk()
            // rollbar-php, rollbar-laravel and pyrollbar add item/ to the endpoint. rollbar.js takes the item URL.
            ->assertJsonPath('data.connection.rollbar.endpoint', 'http://localhost:8080/api/1/')
            ->assertJsonPath('data.connection.rollbar.item_url', 'http://localhost:8080/api/1/item/')
            ->assertJsonPath('data.connection.rollbar.access_token', $project->keys()->where('kind', 'rollbar')->value('public_key'))
            ->assertJsonMissingPath('data.connection.rollbar_endpoint')
            ->assertJsonMissingPath('data.connection.rollbar_access_token');
        $this->getJson('/api/v1/projects/'.Project::factory()->create()->id)->assertNotFound();
        $this->getJson('/api/v1/projects/abc')->assertNotFound();
    }

    public function test_create_and_update_a_project(): void
    {
        [$user, $project] = $this->workspace(Organization::ROLE_ADMIN);
        Sanctum::actingAs($user, ['projects:write']);

        $this->postJson('/api/v1/projects', ['name' => 'Mobile', 'platform' => 'react'])
            ->assertCreated()
            ->assertJsonPath('data.name', 'Mobile')
            ->assertJsonPath('data.platform', 'react');
        $this->assertNotNull(Project::query()->where('name', 'Mobile')->sole()->connectionDetails()['dsn']);

        $this->patchJson("/api/v1/projects/{$project->id}", ['event_retention_days' => 14])->assertOk()->assertJsonPath('data.event_retention_days', 14);
        $this->patchJson("/api/v1/projects/{$project->id}", ['event_retention_days' => 0])->assertUnprocessable();
    }

    public function test_a_member_cannot_create_or_change_projects(): void
    {
        [$user, $project] = $this->workspace(Organization::ROLE_MEMBER);
        Sanctum::actingAs($user, ['*']);

        $this->postJson('/api/v1/projects', ['name' => 'X'])->assertForbidden();
        $this->patchJson("/api/v1/projects/{$project->id}", ['name' => 'Y'])->assertForbidden();
    }

    public function test_list_issues_with_filters_and_cursor_pagination(): void
    {
        [$user, $project] = $this->workspace();
        Issue::factory()->for($project)->count(3)->sequence(
            ['title' => 'A', 'last_seen' => now()->subMinutes(1)],
            ['title' => 'B', 'last_seen' => now()->subMinutes(2)],
            ['title' => 'C', 'last_seen' => now()->subMinutes(3)],
        )->create();
        Issue::factory()->for($project)->resolved()->create(['title' => 'Done']);
        Sanctum::actingAs($user, ['issues:read']);

        $first = $this->getJson("/api/v1/projects/{$project->id}/issues?per_page=2")->assertOk();
        $this->assertSame(['A', 'B'], array_column($first->json('data'), 'title'));
        $cursor = $first->json('meta.next_cursor');
        $this->assertNotNull($cursor);

        $second = $this->getJson("/api/v1/projects/{$project->id}/issues?per_page=2&cursor={$cursor}")->assertOk();
        $this->assertSame(['C'], array_column($second->json('data'), 'title'));
        $this->assertNull($second->json('meta.next_cursor'));
        $this->assertIsString($second->json('meta.prev_cursor'));
        $this->assertArrayNotHasKey('current_page', $second->json('meta'));

        $this->getJson("/api/v1/projects/{$project->id}/issues?status=resolved")->assertJsonPath('data.0.title', 'Done');
        $this->getJson("/api/v1/projects/{$project->id}/issues?status=closed")->assertUnprocessable()->assertJsonValidationErrors('status');
    }

    public function test_get_an_issue_with_the_detail(): void
    {
        [$user, $project] = $this->workspace();
        $issue = Issue::factory()->for($project)->create();
        $older = Event::factory()->for($issue)->fixture('php-laravel-queue-job')->create();
        Event::factory()->for($issue)->fixture('python-chained-exception')->create();
        Sanctum::actingAs($user, ['issues:read']);

        $this->getJson("/api/v1/issues/{$issue->id}")
            ->assertOk()
            ->assertJsonPath('data.exceptions.0.type', 'RefundError')
            ->assertJsonPath('data.navigation.older', $older->event_id);

        $this->getJson("/api/v1/issues/{$issue->id}?event={$older->event_id}")
            ->assertOk()
            ->assertJsonPath('data.laravel.queue_job.queue', 'emails')
            ->assertJsonPath('data.exceptions.0.frames.0.function', 'App\\Services\\InvoiceMailer::send')
            ->assertJsonMissingPath('data.frames');

        $this->getJson('/api/v1/issues/'.Issue::factory()->create()->id)->assertNotFound();
    }

    public function test_update_the_status_and_the_assignee(): void
    {
        [$user, $project, $organization] = $this->workspace(Organization::ROLE_MEMBER);
        $colleague = $this->memberOf($organization);
        $issue = Issue::factory()->for($project)->create(['last_release' => '3.1.0']);
        Sanctum::actingAs($user, ['issues:write']);

        $this->patchJson("/api/v1/issues/{$issue->id}", ['status' => 'resolved', 'in_next_release' => true])
            ->assertOk()
            ->assertJsonPath('data.status', 'resolved')
            ->assertJsonPath('data.resolved_in_release', '3.1.0');

        $this->patchJson("/api/v1/issues/{$issue->id}", ['status' => 'muted', 'muted_until' => '2099-01-01T00:00:00Z'])
            ->assertOk()
            ->assertJsonPath('data.muted_until', '2099-01-01T00:00:00Z');

        $this->patchJson("/api/v1/issues/{$issue->id}", ['status' => 'unresolved', 'assignee_id' => $colleague->id])
            ->assertOk()
            ->assertJsonPath('data.status', 'unresolved')
            ->assertJsonPath('data.assignee.id', $colleague->id);

        $this->patchJson("/api/v1/issues/{$issue->id}", ['assignee_id' => null])->assertOk()->assertJsonPath('data.assignee', null);
        $this->patchJson("/api/v1/issues/{$issue->id}", [])->assertUnprocessable();
        $this->patchJson("/api/v1/issues/{$issue->id}", ['status' => 'muted', 'muted_until' => '2001-01-01T00:00:00Z'])->assertUnprocessable();

        // `prohibits` counts false as present. A client sends in_next_release only when it is true.
        $this->patchJson("/api/v1/issues/{$issue->id}", ['status' => 'resolved', 'in_release' => '3.1.0', 'in_next_release' => false])
            ->assertUnprocessable()
            ->assertJsonValidationErrors(['in_release', 'in_next_release']);
        $this->patchJson("/api/v1/issues/{$issue->id}", ['assignee_id' => $this->memberOf(Organization::factory()->create())->id])
            ->assertUnprocessable()
            ->assertJsonValidationErrors('assignee_id');

        $this->assertSame(IssueStatus::Unresolved, $issue->fresh()->status);
        $this->assertSame(5, $issue->activity()->count());
    }

    public function test_a_read_token_cannot_write(): void
    {
        [$user, $project] = $this->workspace();
        $issue = Issue::factory()->for($project)->create();
        Sanctum::actingAs($user, ['issues:read']);

        $this->patchJson("/api/v1/issues/{$issue->id}", ['status' => 'resolved'])->assertForbidden();
        $this->postJson("/api/v1/issues/{$issue->id}/comments", ['body' => 'x'])->assertForbidden();
    }

    public function test_comments(): void
    {
        [$user, $project] = $this->workspace();
        $issue = Issue::factory()->for($project)->create();
        Sanctum::actingAs($user, ['issues:read', 'issues:write']);

        $this->postJson("/api/v1/issues/{$issue->id}/comments", ['body' => 'Fixed in #42.'])
            ->assertCreated()
            ->assertJsonPath('data.body', 'Fixed in #42.')
            ->assertJsonPath('data.user.id', $user->id);
        $this->postJson("/api/v1/issues/{$issue->id}/comments", ['body' => ''])->assertUnprocessable();

        $this->getJson("/api/v1/issues/{$issue->id}/comments")->assertOk()->assertJsonCount(1, 'data');

        // A comment POST is not idempotent: the same body two times makes two comments.
        $this->postJson("/api/v1/issues/{$issue->id}/comments", ['body' => 'Fixed in #42.'])->assertCreated();
        $this->getJson("/api/v1/issues/{$issue->id}/comments")->assertOk()->assertJsonCount(2, 'data');
    }

    public function test_the_events(): void
    {
        [$user, $project] = $this->workspace();
        $issue = Issue::factory()->for($project)->create();
        $events = Event::factory()->for($issue)->count(3)->create();
        Sanctum::actingAs($user, ['issues:read']);

        $list = $this->getJson("/api/v1/issues/{$issue->id}/events?per_page=2")->assertOk();
        $this->assertSame([$events[2]->event_id, $events[1]->event_id], array_column($list->json('data'), 'event_id'));
        $this->assertArrayNotHasKey('payload', $list->json('data.0'));

        $this->getJson("/api/v1/projects/{$project->id}/events/{$events[0]->event_id}")
            ->assertOk()
            ->assertJsonPath('data.event.event_id', $events[0]->event_id)
            ->assertJsonPath('data.issue.id', $issue->id);

        // Sentry SDKs log the id with no hyphens.
        $this->getJson("/api/v1/projects/{$project->id}/events/".str_replace('-', '', $events[0]->event_id))->assertOk();
        $this->getJson("/api/v1/projects/{$project->id}/events/00000000-0000-4000-8000-000000000000")->assertNotFound();
    }

    public function test_the_releases(): void
    {
        [$user, $project] = $this->workspace();
        $project->releases()->create(['version' => '1.0.0']);
        Sanctum::actingAs($user, ['releases:read']);

        $this->getJson("/api/v1/projects/{$project->id}/releases")
            ->assertOk()
            ->assertJsonPath('data.0.version', '1.0.0')
            ->assertJsonPath('data.0.new_issues', 0)
            ->assertJsonMissingPath('data.0.released_at')
            ->assertJsonPath('meta.next_cursor', null);
    }

    public function test_the_rate_limit(): void
    {
        config(['rustybar.api.rate_limit' => 2]);
        [$user] = $this->workspace();
        Sanctum::actingAs($user, ['*']);

        $this->getJson('/api/v1/projects')->assertOk();
        $this->getJson('/api/v1/projects')->assertOk();
        $this->getJson('/api/v1/projects')->assertTooManyRequests()->assertHeader('Retry-After');
    }
}
