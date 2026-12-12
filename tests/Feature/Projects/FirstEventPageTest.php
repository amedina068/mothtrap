<?php

namespace Tests\Feature\Projects;

use App\Actions\Instance\CreateInstanceOwner;
use App\Actions\Projects\CreateProject;
use App\Http\Middleware\HandleInertiaRequests;
use App\Models\Organization;
use App\Models\Project;
use App\Models\ProjectKey;
use App\Models\User;
use App\Support\ServerTokens;
use Illuminate\Foundation\Testing\RefreshDatabase;
use Illuminate\Support\Facades\DB;
use Inertia\Testing\AssertableInertia as Assert;
use Tests\TestCase;

class FirstEventPageTest extends TestCase
{
    use RefreshDatabase;

    private User $owner;

    private Project $project;

    protected function setUp(): void
    {
        parent::setUp();

        config(['app.url' => 'http://localhost:8080']);

        $this->owner = app(CreateInstanceOwner::class)->create([
            'name' => 'Ada Owner',
            'email' => 'ada@example.com',
            'password' => 'a-long-secret-password',
            'project' => 'Backend',
        ]);
        $this->project = Project::query()->sole();
    }

    private function url(?Project $project = null): string
    {
        return '/projects/'.($project ?? $this->project)->id.'/first-event';
    }

    private function storeEvent(): int
    {
        $issueId = DB::table('issues')->insertGetId([
            'project_id' => $this->project->id,
            'fingerprint' => str_repeat('a', 64),
            'grouping_version' => 1,
            'title' => 'RuntimeException: rustybar test event',
            'level' => 'error',
            'status' => 'unresolved',
            'first_seen' => '2026-12-11 10:00:00',
            'last_seen' => '2026-12-11 10:00:00',
            'times_seen' => 1,
            'created_at' => '2026-12-11 10:00:00',
            'updated_at' => '2026-12-11 10:00:00',
        ]);

        DB::table('events')->insert([
            'project_id' => $this->project->id,
            'issue_id' => $issueId,
            'event_id' => '0f8fad5b-d9cb-469f-a165-70867728950e',
            'received_at' => '2026-12-11 10:00:00',
            'level' => 'error',
            'payload' => 'x',
            'payload_size' => 1,
        ]);

        return $issueId;
    }

    public function test_the_page_shows_the_dsn_the_browser_token_and_the_snippets(): void
    {
        $sentry = $this->project->keys()->where('kind', ProjectKey::KIND_SENTRY)->sole();
        $server = $this->project->keys()->where('scope', ProjectKey::SCOPE_POST_SERVER_ITEM)->sole();
        $client = $this->project->keys()->where('scope', ProjectKey::SCOPE_POST_CLIENT_ITEM)->sole();
        $dsn = "http://{$sentry->public_key}@localhost:8080/{$this->project->id}";

        $this->actingAs($this->owner)
            ->get($this->url())
            ->assertOk()
            ->assertInertia(fn (Assert $page) => $page
                ->component('projects/FirstEvent')
                ->where('project.name', 'Backend')
                ->where('connection.dsn', $dsn)
                ->where('connection.rollbar.access_token', ServerTokens::mask($server->public_key))
                ->where('connection.rollbar.access_token_masked', true)
                ->where('connection.rollbar.endpoint', 'http://localhost:8080/api/1/')
                ->where('connection.rollbar.item_url', 'http://localhost:8080/api/1/item/')
                ->where('client_token', $client->public_key)
                ->where('can.manageKeys', true)
                ->has('snippets.groups', 2)
                ->where('snippets.groups.0.snippets.0.steps.1.code', "SENTRY_LARAVEL_DSN={$dsn}")
                ->where('snippets.groups.1.snippets.0.steps.1.code', "ROLLBAR_TOKEN=<post_server_item token>\nLOG_STACK=single,rollbar")
                ->where('snippets.groups.1.snippets.0.steps.2.code', fn (string $code) => str_contains($code, "'endpoint' => 'http://localhost:8080/api/1/',"))
                ->where('snippets.groups.1.snippets.2.id', 'rollbar-js')
                ->where('snippets.groups.1.snippets.2.steps.1.code', fn (string $code) => str_contains($code, "accessToken: '{$client->public_key}'"))
                ->where('snippets.groups.1.snippets.3.steps.1.code', fn (string $code) => str_contains($code, "endpoint: 'http://localhost:8080/api/1/item/',"))
                ->where('snippets.groups.1.snippets.4.steps.1.code', fn (string $code) => str_contains($code, "endpoint='http://localhost:8080/api/1/',"))
                ->where('snippets.test_event.code', fn (string $code) => str_contains($code, "'http://localhost:8080/api/{$this->project->id}/envelope/'")
                    && str_contains($code, "sentry_key={$sentry->public_key},"))
                ->where('firstEvent', null));
    }

    public function test_an_old_project_without_a_browser_token_gets_a_placeholder_and_no_fallback(): void
    {
        $this->project->keys()->where('scope', ProjectKey::SCOPE_POST_CLIENT_ITEM)->delete();

        $this->actingAs($this->owner)
            ->get($this->url())
            ->assertInertia(fn (Assert $page) => $page
                ->where('client_token', null)
                ->where('snippets.groups.1.snippets.2.id', 'rollbar-js')
                ->where('snippets.groups.1.snippets.2.steps.1.code', fn (string $code) => str_contains($code, "accessToken: '<post_client_item token>'")));
    }

    public function test_the_create_browser_token_button_adds_one_browser_token(): void
    {
        $this->project->keys()->where('scope', ProjectKey::SCOPE_POST_CLIENT_ITEM)->delete();

        $this->actingAs($this->owner)
            ->from($this->url())
            ->post("/projects/{$this->project->id}/keys", ['name' => 'Browser token', 'kind' => ProjectKey::KIND_ROLLBAR, 'scope' => ProjectKey::SCOPE_POST_CLIENT_ITEM])
            ->assertRedirect($this->url());

        $client = $this->project->keys()->where('scope', ProjectKey::SCOPE_POST_CLIENT_ITEM)->sole();

        $this->actingAs($this->owner)
            ->get($this->url())
            ->assertInertia(fn (Assert $page) => $page->where('client_token', $client->public_key));
    }

    public function test_a_member_cannot_create_a_browser_token(): void
    {
        $this->project->keys()->where('scope', ProjectKey::SCOPE_POST_CLIENT_ITEM)->delete();
        $member = User::factory()->create();
        $this->project->organization->users()->attach($member->id, ['role' => Organization::ROLE_MEMBER]);

        $this->actingAs($member)
            ->get($this->url())
            ->assertInertia(fn (Assert $page) => $page->where('client_token', null)->where('can.manageKeys', false));

        $this->actingAs($member)
            ->post("/projects/{$this->project->id}/keys", ['name' => 'Browser token', 'kind' => ProjectKey::KIND_ROLLBAR, 'scope' => ProjectKey::SCOPE_POST_CLIENT_ITEM])
            ->assertForbidden();

        $this->assertSame(0, $this->project->keys()->where('scope', ProjectKey::SCOPE_POST_CLIENT_ITEM)->count());
    }

    public function test_the_page_reports_the_first_event(): void
    {
        $issueId = $this->storeEvent();

        $this->actingAs($this->owner)
            ->get($this->url())
            ->assertInertia(fn (Assert $page) => $page
                ->where('firstEvent.issue_id', $issueId)
                ->where('firstEvent.issue_url', route('projects.issues.show', [$this->project, $issueId]))
                ->where('firstEvent.title', 'RuntimeException: rustybar test event')
                ->has('firstEvent.received_at'));
    }

    public function test_a_partial_reload_returns_only_the_first_event(): void
    {
        $this->storeEvent();

        $this->actingAs($this->owner)
            ->get($this->url(), [
                'X-Inertia' => 'true',
                'X-Inertia-Version' => (string) app(HandleInertiaRequests::class)->version(request()),
                'X-Inertia-Partial-Component' => 'projects/FirstEvent',
                'X-Inertia-Partial-Data' => 'firstEvent',
            ])
            ->assertOk()
            ->assertJsonPath('props.firstEvent.title', 'RuntimeException: rustybar test event')
            ->assertJsonMissingPath('props.snippets');
    }

    public function test_a_guest_goes_to_the_login_page(): void
    {
        $this->get($this->url())->assertRedirect('/login');
    }

    public function test_a_user_of_another_organization_gets_404(): void
    {
        $other = User::factory()->create();
        $organization = Organization::query()->create(['name' => 'Other', 'slug' => 'other']);
        $organization->users()->attach($other->id, ['role' => Organization::ROLE_OWNER]);

        $this->actingAs($other)->get($this->url())->assertNotFound();
    }

    public function test_a_member_of_the_organization_can_open_the_page(): void
    {
        $member = User::factory()->create();
        $this->project->organization->users()->attach($member->id, ['role' => Organization::ROLE_MEMBER]);

        $this->actingAs($member)->get($this->url())->assertOk();
    }

    public function test_a_project_with_no_rollbar_token_still_shows_the_page(): void
    {
        $project = app(CreateProject::class)->handle($this->project->organization, 'Frontend');
        $project->keys()->where('kind', ProjectKey::KIND_ROLLBAR)->delete();

        $this->actingAs($this->owner)
            ->get($this->url($project))
            ->assertOk()
            ->assertInertia(fn (Assert $page) => $page->where('connection.rollbar.access_token', null));
    }
}
