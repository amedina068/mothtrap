<?php

namespace Tests\Feature\Projects;

use App\Enums\SignalKind;
use App\Mcp\Admin\Tools\CreateProjectTool;
use App\Mcp\Servers\InstanceAdminServer;
use App\Models\Organization;
use App\Models\Project;
use App\Models\ProjectKey;
use App\Models\User;
use App\Support\InstanceSetup;
use Illuminate\Foundation\Testing\RefreshDatabase;
use Laravel\Sanctum\Sanctum;
use Tests\Concerns\CreatesWorkspace;
use Tests\TestCase;

/**
 * Each entry point that creates a project goes through CreateProject. A new
 * project gets a browser token, so the browser snippet never needs the
 * server token, and a "New issues" alert rule.
 */
class CreateProjectTest extends TestCase
{
    use CreatesWorkspace;
    use RefreshDatabase;

    private function assertNewProjectDefaults(string $name): void
    {
        $project = Project::query()->where('name', $name)->sole();

        $client = $project->keys()->where('scope', ProjectKey::SCOPE_POST_CLIENT_ITEM)->get();
        $this->assertCount(1, $client);
        $this->assertSame(ProjectKey::KIND_ROLLBAR, $client[0]->kind);
        $this->assertTrue($client[0]->is_active);

        // The browser token is a different key than the server token.
        $server = $project->keys()->where('scope', ProjectKey::SCOPE_POST_SERVER_ITEM)->sole();
        $this->assertNotSame($server->public_key, $client[0]->public_key);

        $rule = $project->alertRules()->sole();
        $this->assertSame('New issues', $rule->name);
        $this->assertSame(SignalKind::NewIssue, $rule->trigger);
    }

    public function test_the_setup_page_creates_the_first_project_with_the_defaults(): void
    {
        $this->post('/setup', [
            'token' => InstanceSetup::token(),
            'name' => 'Ada Owner',
            'email' => 'ada@example.com',
            'password' => 'a-long-secret-password',
            'password_confirmation' => 'a-long-secret-password',
            'organization' => 'Acme',
            'project' => 'Backend',
        ])->assertRedirect();

        $this->assertNewProjectDefaults('Backend');
    }

    public function test_the_web_form_creates_a_project_with_the_defaults(): void
    {
        [$owner] = $this->workspace();

        $this->actingAs($owner)->post('/projects', ['name' => 'Storefront', 'platform' => 'php'])->assertRedirect();

        $this->assertNewProjectDefaults('Storefront');
    }

    public function test_the_api_creates_a_project_with_the_defaults(): void
    {
        [$admin] = $this->workspace(Organization::ROLE_ADMIN);
        Sanctum::actingAs($admin, ['projects:write']);

        $this->postJson('/api/v1/projects', ['name' => 'Worker'])->assertCreated();

        $this->assertNewProjectDefaults('Worker');
    }

    public function test_the_admin_mcp_tool_creates_a_project_with_the_defaults(): void
    {
        $owner = User::factory()->create();
        $owner->forceFill(['is_owner' => true])->save();
        Organization::factory()->create()->users()->attach($owner->id, ['role' => Organization::ROLE_OWNER]);

        InstanceAdminServer::tool(CreateProjectTool::class, ['name' => 'Billing API', 'platform' => 'php']);

        $this->assertNewProjectDefaults('Billing API');
    }

    public function test_the_cli_creates_a_project_with_the_defaults(): void
    {
        Organization::factory()->create();

        $this->artisan('rustybar:project:create', ['--name' => 'Jobs', '--json' => true])->assertExitCode(0);

        $this->assertNewProjectDefaults('Jobs');
    }

    public function test_an_existing_project_gets_no_browser_token_and_no_rule_after_migrate(): void
    {
        [, $project] = $this->workspace();

        $this->artisan('migrate')->assertExitCode(0);

        $this->assertSame(0, $project->keys()->count());
        $this->assertSame(0, $project->alertRules()->count());
    }
}
