<?php

namespace Tests\Feature\Projects;

use App\Mcp\Servers\RustybarServer;
use App\Mcp\Tools\ListProjectsTool;
use App\Models\Organization;
use App\Models\Project;
use App\Models\ProjectKey;
use App\Models\User;
use Illuminate\Foundation\Testing\RefreshDatabase;
use Inertia\Testing\AssertableInertia as Assert;
use Laravel\Sanctum\Sanctum;
use Tests\Concerns\CreatesWorkspace;
use Tests\TestCase;

/**
 * The Rollbar post_server_item token can write any event to a project. Only
 * an owner or an admin sees it, and a token needs projects:write. The DSN and
 * a post_client_item token are public by design, so each member sees them.
 */
class ServerTokenVisibilityTest extends TestCase
{
    use CreatesWorkspace;
    use RefreshDatabase;

    private Project $project;

    private Organization $organization;

    private string $serverToken;

    private string $clientToken;

    protected function setUp(): void
    {
        parent::setUp();

        [, $this->project, $this->organization] = $this->workspace();
        $this->project->keys()->create(['name' => 'Default', 'kind' => ProjectKey::KIND_SENTRY, 'public_key' => ProjectKey::newPublicKey()]);
        $this->serverToken = $this->project->keys()->create(['name' => 'Server', 'kind' => ProjectKey::KIND_ROLLBAR, 'public_key' => ProjectKey::newPublicKey(), 'scope' => ProjectKey::SCOPE_POST_SERVER_ITEM])->public_key;
        $this->clientToken = $this->project->keys()->create(['name' => 'Browser', 'kind' => ProjectKey::KIND_ROLLBAR, 'public_key' => ProjectKey::newPublicKey(), 'scope' => ProjectKey::SCOPE_POST_CLIENT_ITEM])->public_key;
    }

    private function user(string $role): User
    {
        return $this->memberOf($this->organization, $role);
    }

    private function assertMasked(?string $value): void
    {
        $this->assertNotNull($value);
        $this->assertNotSame($this->serverToken, $value);
        $this->assertStringStartsWith(substr($this->serverToken, 0, 4), (string) $value);
        $this->assertStringNotContainsString(substr($this->serverToken, 4), (string) $value);
    }

    public function test_the_api_masks_the_server_token_for_a_member_and_a_read_only_token(): void
    {
        Sanctum::actingAs($this->user(Organization::ROLE_MEMBER), ['projects:read', 'projects:write']);
        $member = $this->getJson("/api/v1/projects/{$this->project->id}")->assertOk();
        $this->assertMasked($member->json('data.connection.rollbar.access_token'));
        $this->assertTrue($member->json('data.connection.rollbar.access_token_masked'));
        $this->assertNotNull($member->json('data.connection.dsn'));

        $admin = $this->user(Organization::ROLE_ADMIN);
        Sanctum::actingAs($admin, ['projects:read']);
        $this->assertMasked($this->getJson("/api/v1/projects/{$this->project->id}")->json('data.connection.rollbar.access_token'));

        Sanctum::actingAs($admin, ['projects:read', 'projects:write']);
        $this->getJson("/api/v1/projects/{$this->project->id}")
            ->assertJsonPath('data.connection.rollbar.access_token', $this->serverToken)
            ->assertJsonPath('data.connection.rollbar.access_token_masked', false);
    }

    public function test_the_creator_of_a_project_gets_the_token_from_the_api(): void
    {
        [$admin] = $this->workspace(Organization::ROLE_ADMIN);
        Sanctum::actingAs($admin, ['projects:write']);

        $token = $this->postJson('/api/v1/projects', ['name' => 'Worker'])->assertCreated()->json('data.connection.rollbar.access_token');

        $this->assertSame(Project::query()->where('name', 'Worker')->sole()->keys()->where('scope', ProjectKey::SCOPE_POST_SERVER_ITEM)->value('public_key'), $token);
    }

    public function test_list_projects_masks_the_server_token_for_a_member(): void
    {
        $member = $this->user(Organization::ROLE_MEMBER);
        $member->withAccessToken($member->createToken('agent', ['*'])->accessToken);
        $data = $this->toolData($member);
        $this->assertMasked($data['projects'][0]['rollbar']['access_token']);
        $this->assertNotNull($data['projects'][0]['dsn']);

        $admin = $this->user(Organization::ROLE_ADMIN);
        $admin->withAccessToken($admin->createToken('agent', ['projects:read'])->accessToken);
        $this->assertMasked($this->toolData($admin)['projects'][0]['rollbar']['access_token']);

        $admin->withAccessToken($admin->createToken('agent', ['projects:read', 'projects:write'])->accessToken);
        $this->assertSame($this->serverToken, $this->toolData($admin)['projects'][0]['rollbar']['access_token']);
    }

    /**
     * @return array<string, mixed>
     */
    private function toolData(User $user): array
    {
        $response = RustybarServer::actingAs($user)->tool(ListProjectsTool::class);
        $raw = (fn () => $this->response->toArray())->call($response);

        return json_decode($raw['result']['content'][0]['text'], true);
    }

    /**
     * The page masks the server token for each role. An owner or an admin
     * gets the full value one time, after a create or a rotate.
     */
    public function test_the_keys_page_masks_only_the_server_token_for_each_role(): void
    {
        foreach ([Organization::ROLE_MEMBER, Organization::ROLE_ADMIN, Organization::ROLE_OWNER] as $role) {
            $this->actingAs($this->user($role))
                ->get("/projects/{$this->project->id}/keys")
                ->assertInertia(fn (Assert $page) => $page
                    ->where('keys', function ($keys): bool {
                        $byScope = collect($keys)->keyBy(fn (array $key): string => $key['scope'] ?? 'sentry');
                        $this->assertMasked($byScope['post_server_item']['public_key']);
                        $this->assertTrue($byScope['post_server_item']['masked']);
                        $this->assertSame($this->clientToken, $byScope['post_client_item']['public_key']);
                        $this->assertFalse($byScope['post_client_item']['masked']);
                        $this->assertNotNull($byScope['sentry']['dsn']);

                        return true;
                    }));
        }
    }

    /**
     * The setup page holds the DSN and the browser token, never the server
     * token. Inertia escapes the quotes of the data-page JSON in the HTML, so
     * the scan also reads the decoded HTML.
     */
    public function test_the_first_run_page_never_holds_the_server_token(): void
    {
        $legacy = Project::factory()->for($this->organization)->create(['name' => 'Legacy']);
        $legacyToken = $legacy->keys()->create(['name' => 'Server', 'kind' => ProjectKey::KIND_ROLLBAR, 'public_key' => ProjectKey::newPublicKey(), 'scope' => ProjectKey::SCOPE_POST_SERVER_ITEM])->public_key;

        foreach ([Organization::ROLE_OWNER, Organization::ROLE_ADMIN, Organization::ROLE_MEMBER] as $role) {
            $user = $this->user($role);

            foreach ([[$this->project, $this->serverToken], [$legacy, $legacyToken]] as [$project, $token]) {
                $response = $this->actingAs($user)->get("/projects/{$project->id}/first-event")->assertOk();
                $html = (string) $response->getContent();

                $this->assertStringNotContainsString($token, $html, "{$role} HTML");
                $this->assertStringNotContainsString($token, html_entity_decode($html, ENT_QUOTES | ENT_HTML5), "{$role} decoded HTML");
                $this->assertStringNotContainsString($token, (string) json_encode($response->viewData('page')['props']), "{$role} props");
            }
        }

        $this->actingAs($this->user(Organization::ROLE_ADMIN))
            ->get("/projects/{$this->project->id}/first-event")
            ->assertInertia(fn (Assert $page) => $page->where('client_token', $this->clientToken));
    }
}
