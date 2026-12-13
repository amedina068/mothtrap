<?php

namespace Tests\Feature\Dashboard;

use App\Actions\Projects\CreateProject;
use App\Models\Environment;
use App\Models\Event;
use App\Models\Issue;
use App\Models\IssueHourlyCount;
use App\Models\Organization;
use App\Models\Project;
use App\Models\ProjectKey;
use App\Models\User;
use App\Queries\ProjectStats;
use Illuminate\Foundation\Testing\RefreshDatabase;
use Inertia\Testing\AssertableInertia as Assert;
use Laravel\Sanctum\Sanctum;
use RuntimeException;
use Tests\Concerns\CreatesWorkspace;
use Tests\TestCase;

class ProjectPagesTest extends TestCase
{
    use CreatesWorkspace;
    use RefreshDatabase;

    public function test_the_project_list_sends_the_counts_and_the_sparkline_later(): void
    {
        [$user, $project] = $this->workspace();
        $issue = Issue::factory()->for($project)->create(['last_seen' => '2026-12-12 09:30:00']);
        Issue::factory()->for($project)->resolved()->create(['last_seen' => '2026-12-11 09:30:00']);
        IssueHourlyCount::factory()->for($issue)->create(['hour' => now()->startOfHour(), 'count' => 4]);

        $this->actingAs($user)->get('/projects')
            ->assertOk()
            ->assertInertia(fn (Assert $page) => $page
                ->component('projects/Index')
                ->has('projects', 1)
                ->where('projects.0.id', $project->id)
                ->where('projects.0.name', 'Checkout')
                ->missing('projects.0.unresolved_count')
                ->missing('stats')
                ->where('can.create', true)
                ->where('workspace.organization.name', 'Acme')
                ->where('workspace.project', null)
                ->loadDeferredProps(fn (Assert $reload) => $reload
                    ->has('stats', 1)
                    ->where('stats.0.id', $project->id)
                    ->where('stats.0.unresolved_count', 1)
                    ->where('stats.0.events_24h', 4)
                    ->where('stats.0.sparkline.23', 4)
                    ->where('stats.0.last_seen', '2026-12-12T09:30:00Z')));
    }

    public function test_the_project_list_rescues_a_failed_count(): void
    {
        [$user] = $this->workspace();
        $this->instance(ProjectStats::class, new class extends ProjectStats
        {
            public function forProjects(array $projectIds): array
            {
                throw new RuntimeException('The database did not answer.');
            }
        });

        $first = $this->actingAs($user)->get('/projects')->assertOk();
        $page = $first->viewData('page');

        $this->actingAs($user)->get('/projects', [
            'X-Inertia' => 'true',
            'X-Inertia-Version' => (string) $page['version'],
            'X-Inertia-Partial-Component' => 'projects/Index',
            'X-Inertia-Partial-Data' => 'stats',
        ])
            ->assertOk()
            ->assertJsonPath('rescuedProps', ['stats'])
            ->assertJsonMissingPath('props.stats');
    }

    public function test_an_organization_with_no_project_gets_no_deferred_counts(): void
    {
        $user = User::factory()->create();
        $organization = Organization::factory()->create();
        $organization->users()->attach($user->id, ['role' => Organization::ROLE_OWNER]);

        $this->actingAs($user)->get('/projects')
            ->assertOk()
            ->assertInertia(fn (Assert $page) => $page
                ->has('projects', 0)
                ->where('stats', [])
                ->where('can.create', true));
    }

    public function test_a_user_with_no_organization_sees_an_empty_list(): void
    {
        $this->actingAs(User::factory()->create())->get('/projects')
            ->assertOk()
            ->assertInertia(fn (Assert $page) => $page->component('projects/Index')->has('projects', 0)->where('stats', [])->where('workspace', null));
    }

    public function test_an_admin_creates_a_project_with_keys(): void
    {
        [$user, , $organization] = $this->workspace(Organization::ROLE_ADMIN);

        $this->actingAs($user)->get('/projects/create')->assertOk();
        $response = $this->actingAs($user)->post('/projects', ['name' => 'Billing API', 'platform' => 'laravel']);

        $project = Project::query()->where('name', 'Billing API')->sole();
        // The first-run page shows the DSN and the SDK snippets.
        $response->assertRedirect("/projects/{$project->id}/first-event");
        $this->assertSame($organization->id, $project->organization_id);
        $this->assertSame('laravel', $project->platform);
        $this->assertSame(3, $project->keys()->count());
    }

    public function test_a_new_project_gets_the_default_rate_limit(): void
    {
        [$user] = $this->workspace(Organization::ROLE_ADMIN);

        $this->actingAs($user)->post('/projects', ['name' => 'Billing API', 'platform' => 'laravel'])->assertSessionHasNoErrors();
        Sanctum::actingAs($user, ['projects:write']);
        $this->postJson('/api/v1/projects', ['name' => 'Worker'])->assertCreated();

        foreach (['Billing API', 'Worker'] as $name) {
            $project = Project::query()->where('name', $name)->sole();
            // The DSN is public, so a new project has a limit. Each key has no
            // own limit, so a higher project limit applies to all the keys.
            $this->assertSame(CreateProject::DEFAULT_RATE_LIMIT_PER_MINUTE, $project->rate_limit_per_minute);
            $this->assertSame(1000, $project->rate_limit_per_minute);
            $this->assertSame([null, null, null], $project->keys()->orderBy('id')->pluck('rate_limit_per_minute')->all());
        }
    }

    public function test_a_member_cannot_create_a_project(): void
    {
        [$user] = $this->workspace(Organization::ROLE_MEMBER);

        $this->actingAs($user)->get('/projects/create')->assertForbidden();
        $this->actingAs($user)->post('/projects', ['name' => 'X', 'platform' => 'php'])->assertForbidden();
    }

    public function test_a_project_of_another_organization_answers_404(): void
    {
        [$user] = $this->workspace();
        $other = Project::factory()->create();

        foreach (['', '/issues', '/releases', '/alerts', '/keys', '/settings'] as $path) {
            $this->actingAs($user)->get("/projects/{$other->id}{$path}")->assertNotFound();
        }
    }

    public function test_the_settings_page_and_update(): void
    {
        [$user, $project] = $this->workspace(Organization::ROLE_ADMIN);
        Environment::factory()->for($project)->create(['name' => 'staging']);

        $this->actingAs($user)->get("/projects/{$project->id}/settings")
            ->assertOk()
            ->assertInertia(fn (Assert $page) => $page
                ->component('projects/Settings')
                ->where('project.grouping_version', 1)
                ->where('project.event_retention_days', 90)
                ->where('environments.0.name', 'staging')
                ->where('workspace.project.id', $project->id));

        $this->actingAs($user)->patch("/projects/{$project->id}/settings", [
            'name' => 'Checkout web',
            'platform' => 'vue',
            'event_retention_days' => 30,
            'rate_limit_per_minute' => 600,
            'scrub_defaults' => true,
            'scrub_rules' => ['IBAN', 'phone', 'iban'],
        ])->assertRedirect()->assertSessionHasNoErrors();

        $project->refresh();
        $this->assertSame('Checkout web', $project->name);
        $this->assertSame(30, $project->event_retention_days);
        $this->assertSame(600, $project->rate_limit_per_minute);
        $this->assertSame(['iban', 'phone'], $project->scrub_rules);
        $this->assertSame(1, $project->grouping_version);
    }

    public function test_the_settings_refuse_bad_values(): void
    {
        [$user, $project] = $this->workspace(Organization::ROLE_ADMIN);

        $this->actingAs($user)->patch("/projects/{$project->id}/settings", [
            'name' => '',
            'event_retention_days' => 0,
            'scrub_defaults' => true,
            'scrub_rules' => ['a b'],
        ])->assertSessionHasErrors(['name', 'event_retention_days', 'scrub_rules.0']);
    }

    public function test_a_member_reads_the_settings_but_cannot_change_them(): void
    {
        [$user, $project] = $this->workspace(Organization::ROLE_MEMBER);

        $this->actingAs($user)->get("/projects/{$project->id}/settings")
            ->assertOk()
            ->assertInertia(fn (Assert $page) => $page->where('can.update', false));
        $this->actingAs($user)->patch("/projects/{$project->id}/settings", ['name' => 'X', 'event_retention_days' => 9, 'scrub_defaults' => true, 'scrub_rules' => []])
            ->assertForbidden();
    }

    public function test_an_environment_can_be_hidden(): void
    {
        [$user, $project] = $this->workspace();
        $environment = Environment::factory()->for($project)->create(['name' => 'staging']);

        $this->actingAs($user)->patch("/projects/{$project->id}/environments/{$environment->id}", ['is_hidden' => true])->assertRedirect();

        $this->assertTrue($environment->fresh()->is_hidden);
    }

    public function test_delete_the_project_with_its_events(): void
    {
        [$user, $project] = $this->workspace();
        $issue = Issue::factory()->for($project)->create();
        Event::factory()->for($issue)->create();

        $this->actingAs($user)->delete("/projects/{$project->id}", ['confirm_name' => 'wrong'])->assertSessionHasErrors('confirm_name');
        $this->actingAs($user)->delete("/projects/{$project->id}", ['confirm_name' => 'Checkout'])->assertRedirect('/projects');

        $this->assertModelMissing($project);
        $this->assertSame(0, Event::query()->count());
        $this->assertSame(0, Issue::query()->count());
    }

    public function test_the_keys_page_and_the_key_actions(): void
    {
        [$user, $project] = $this->workspace(Organization::ROLE_ADMIN);
        $key = ProjectKey::factory()->for($project)->create();

        $this->actingAs($user)->get("/projects/{$project->id}/keys")
            ->assertOk()
            ->assertInertia(fn (Assert $page) => $page
                ->component('projects/Keys')
                ->where('keys.0.dsn', "http://{$key->public_key}@localhost:8080/{$project->id}")
                ->where('rollbar', ['endpoint' => 'http://localhost:8080/api/1/', 'item_url' => 'http://localhost:8080/api/1/item/'])
                ->missing('rollbarEndpoint')
                ->where('can.manage', true));

        $this->actingAs($user)->post("/projects/{$project->id}/keys", [
            'name' => 'Browser',
            'kind' => 'rollbar',
            'scope' => 'post_client_item',
            'rate_limit_per_minute' => 100,
        ])->assertRedirect()->assertSessionHasNoErrors();
        $this->assertDatabaseHas('project_keys', ['project_id' => $project->id, 'name' => 'Browser', 'scope' => 'post_client_item', 'rate_limit_per_minute' => 100]);

        $this->actingAs($user)->patch("/projects/{$project->id}/keys/{$key->id}", ['is_active' => false])->assertRedirect();
        $this->assertFalse($key->fresh()->is_active);

        $this->actingAs($user)->patch("/projects/{$project->id}/keys/{$key->id}", ['rate_limit_per_minute' => 50])->assertRedirect();
        $this->assertSame(50, $key->fresh()->rate_limit_per_minute);

        $old = $key->public_key;
        $this->actingAs($user)->post("/projects/{$project->id}/keys/{$key->id}/rotate")->assertRedirect();
        $this->assertNotSame($old, $key->fresh()->public_key);
        $this->assertMatchesRegularExpression('/^[0-9a-f]{32}$/', $key->fresh()->public_key);
    }

    public function test_a_rollbar_token_needs_a_scope(): void
    {
        [$user, $project] = $this->workspace();

        $this->actingAs($user)->post("/projects/{$project->id}/keys", ['name' => 'T', 'kind' => 'rollbar'])->assertSessionHasErrors('scope');
    }

    public function test_a_key_of_another_project_answers_404(): void
    {
        [$user, $project] = $this->workspace();
        $other = ProjectKey::factory()->for(Project::factory()->for($project->organization))->create();

        $this->actingAs($user)->post("/projects/{$project->id}/keys/{$other->id}/rotate")->assertNotFound();
    }

    public function test_a_member_cannot_change_keys(): void
    {
        [$user, $project] = $this->workspace(Organization::ROLE_MEMBER);
        $key = ProjectKey::factory()->for($project)->create();

        $this->actingAs($user)->post("/projects/{$project->id}/keys/{$key->id}/rotate")->assertForbidden();
    }

    public function test_the_releases_page(): void
    {
        [$user, $project] = $this->workspace();
        $project->releases()->create(['version' => '1.0.0']);
        $project->releases()->create(['version' => '1.1.0']);
        $issue = Issue::factory()->for($project)->create(['first_release' => '1.1.0']);
        Event::factory()->for($issue)->create(['release' => '1.1.0', 'received_at' => '2026-12-10 10:00:00']);
        Event::factory()->for($issue)->create(['release' => '1.1.0', 'received_at' => '2026-12-11 10:00:00']);

        $this->actingAs($user)->get("/projects/{$project->id}/releases")
            ->assertOk()
            ->assertInertia(fn (Assert $page) => $page
                ->component('releases/Index')
                ->has('releases.data', 2)
                ->where('releases.data.0.version', '1.1.0')
                ->where('releases.data.0.events', 2)
                ->where('releases.data.0.new_issues', 1)
                ->where('releases.data.0.first_event', '2026-12-10T10:00:00Z')
                ->where('releases.data.0.last_event', '2026-12-11T10:00:00Z')
                ->where('releases.data.1.events', 0));
    }

    public function test_the_dashboard_route_redirects_to_the_projects(): void
    {
        [$user] = $this->workspace();

        $this->actingAs($user)->get('/dashboard')->assertRedirect('/projects');
    }
}
