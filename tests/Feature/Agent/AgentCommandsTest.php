<?php

namespace Tests\Feature\Agent;

use App\Jobs\RecordQueueHeartbeat;
use App\Models\Organization;
use App\Models\Project;
use App\Models\User;
use Illuminate\Console\Scheduling\Schedule;
use Illuminate\Foundation\Testing\RefreshDatabase;
use Illuminate\Support\Facades\Artisan;
use Illuminate\Support\Facades\Password;
use Laravel\Sanctum\PersonalAccessToken;
use Tests\Concerns\CreatesOwner;
use Tests\Concerns\RunsJsonCommands;
use Tests\TestCase;

class AgentCommandsTest extends TestCase
{
    use CreatesOwner, RefreshDatabase, RunsJsonCommands;

    private User $owner;

    protected function setUp(): void
    {
        parent::setUp();
        $this->owner = $this->createOwner();
    }

    public function test_mcp_connect_prints_the_line_of_each_client(): void
    {
        [$exit, $json] = $this->runJson('rustybar:mcp:connect', ['--client' => 'claude']);

        $this->assertSame(0, $exit);
        $this->assertSame('claude mcp add --transport http rustybar http://localhost:8080/mcp --header "Authorization: Bearer ${RUSTYBAR_TOKEN}"', $json['data']['command']);
        $this->assertNull($json['data']['token']);
        $this->assertStringContainsString('mcp:start rustybar-admin', $json['data']['admin']['claude']);

        [, $json] = $this->runJson('rustybar:mcp:connect', ['--client' => 'codex']);
        $this->assertSame('codex mcp add rustybar --url http://localhost:8080/mcp --bearer-token-env-var RUSTYBAR_TOKEN', $json['data']['command']);
        $this->assertStringContainsString('[mcp_servers.rustybar]', $json['data']['config_toml']);

        [, $json] = $this->runJson('rustybar:mcp:connect', ['--client' => 'cursor']);
        $this->assertSame('http://localhost:8080/mcp', $json['data']['config']['mcpServers']['rustybar']['url']);

        [$exit, $json] = $this->runJson('rustybar:mcp:connect', ['--client' => 'vim']);
        $this->assertSame(2, $exit);
        $this->assertSame('invalid_client', $json['errors'][0]['code']);
    }

    public function test_mcp_connect_with_a_new_token_puts_the_token_in_the_output(): void
    {
        [$exit, $json] = $this->runJson('rustybar:mcp:connect', ['--client' => 'json', '--token' => 'new']);

        $this->assertSame(0, $exit);
        $value = $json['data']['token']['value'];
        $this->assertSame('mcp-json', $json['data']['token']['name']);
        $this->assertSame('Bearer '.$value, $json['data']['config']['mcpServers']['rustybar']['headers']['Authorization']);
        $this->assertSame('export RUSTYBAR_TOKEN='.escapeshellarg($value), $json['data']['env']);
        $this->assertTrue(PersonalAccessToken::findToken($value)->tokenable->is($this->owner));

        [$exit] = $this->runJson('rustybar:mcp:connect', ['--token' => 'old']);
        $this->assertSame(2, $exit);
    }

    public function test_user_list_shows_the_users_and_their_organizations(): void
    {
        User::factory()->create(['name' => 'Second Person', 'email' => 'second@example.com']);

        [$exit, $json] = $this->runJson('rustybar:user:list');

        $this->assertSame(0, $exit);
        $users = $json['data']['users'];
        $this->assertSame(['owner@example.com', 'second@example.com'], array_column($users, 'email'));
        $this->assertSame(['id', 'name', 'email', 'is_owner', 'email_verified', 'two_factor', 'organizations', 'created_at'], array_keys($users[0]));
        $this->assertTrue($users[0]['is_owner']);
        $this->assertSame('owner', $users[0]['organizations'][0]['role']);

        [, $json] = $this->runJson('rustybar:user:list', ['--search' => 'second']);
        $this->assertSame(['second@example.com'], array_column($json['data']['users'], 'email'));
    }

    public function test_user_password_returns_a_one_time_reset_link_and_no_password(): void
    {
        $this->owner->forceFill(['two_factor_secret' => encrypt('secret'), 'two_factor_confirmed_at' => now()])->save();

        [$exit, $json] = $this->runJson('rustybar:user:password', ['email' => 'owner@example.com', '--reset-two-factor' => true]);

        $this->assertSame(0, $exit);
        $data = $json['data'];
        $this->assertSame(['id' => $this->owner->id, 'email' => 'owner@example.com'], $data['user']);
        $this->assertStringStartsWith('http://localhost:8080/reset-password/', $data['reset_url']);
        $this->assertSame(60, $data['expires_in_minutes']);
        $this->assertTrue($data['two_factor_reset']);
        $this->assertNull($this->owner->fresh()->two_factor_secret);

        $token = basename((string) parse_url($data['reset_url'], PHP_URL_PATH));
        $this->assertTrue(Password::broker()->tokenExists($this->owner, $token));

        [$exit, $json] = $this->runJson('rustybar:user:password', ['email' => 'nobody@example.com']);
        $this->assertSame(2, $exit);
        $this->assertSame('user_not_found', $json['errors'][0]['code']);
    }

    public function test_user_password_has_no_password_option(): void
    {
        $this->assertFalse(Artisan::all()['rustybar:user:password']->getDefinition()->hasOption('password'));
    }

    public function test_project_create_returns_the_dsn_and_the_rollbar_token(): void
    {
        [$exit, $json] = $this->runJson('rustybar:project:create', ['--name' => 'Billing API', '--platform' => 'php']);

        $this->assertSame(0, $exit);
        $project = $json['data']['project'];
        $this->assertSame('Billing API', $project['name']);
        $this->assertSame('billing-api', $project['slug']);
        $this->assertSame('php', $project['platform']);
        $this->assertSame('acme', $project['organization']['slug']);
        $this->assertMatchesRegularExpression('#^http://[0-9a-f]{32}@localhost:8080/'.$project['id'].'$#', $project['dsn']);
        $this->assertSame(['endpoint' => 'http://localhost:8080/api/1/', 'item_url' => 'http://localhost:8080/api/1/item/'], array_intersect_key($project['rollbar'], array_flip(['endpoint', 'item_url'])));
        $this->assertMatchesRegularExpression('/^[0-9a-f]{32}$/', $project['rollbar']['access_token']);
        $this->assertArrayNotHasKey('rollbar_endpoint', $project);
        $this->assertSame('php', Project::query()->find($project['id'])->platform);

        [$exit, $json] = $this->runJson('rustybar:project:create', ['--platform' => 'php']);
        $this->assertSame(2, $exit);
        $this->assertSame('missing_option', $json['errors'][0]['code']);

        [$exit, $json] = $this->runJson('rustybar:project:create', ['--name' => 'X', '--organization' => 'nope']);
        $this->assertSame(2, $exit);
        $this->assertSame('organization_not_found', $json['errors'][0]['code']);

        [$exit] = $this->runJson('rustybar:project:create', ['--name' => 'X', '--platform' => 'Not A Platform!']);
        $this->assertSame(2, $exit);
    }

    public function test_project_create_picks_the_organization_by_slug(): void
    {
        $other = Organization::query()->create(['name' => 'Beta', 'slug' => 'beta']);

        [, $json] = $this->runJson('rustybar:project:create', ['--name' => 'Web', '--organization' => 'beta']);

        $this->assertSame($other->id, $json['data']['project']['organization']['id']);
    }

    public function test_project_list_and_project_keys(): void
    {
        [$exit, $json] = $this->runJson('rustybar:project:list');

        $this->assertSame(0, $exit);
        $this->assertSame(['Shop'], array_column($json['data']['projects'], 'name'));
        $this->assertArrayHasKey('dsn', $json['data']['projects'][0]);
        $this->assertSame('http://localhost:8080/api/1/', $json['data']['projects'][0]['rollbar']['endpoint']);
        $this->assertSame(0, $json['data']['projects'][0]['unresolved_issues']);

        foreach (['shop', (string) $this->firstProject()->id] as $reference) {
            [$exit, $json] = $this->runJson('rustybar:project:keys', ['project' => $reference]);

            $this->assertSame(0, $exit);
            $this->assertSame(['rollbar', 'rollbar', 'sentry'], collect($json['data']['keys'])->pluck('kind')->sort()->values()->all());
            $this->assertSame(['endpoint' => 'http://localhost:8080/api/1/', 'item_url' => 'http://localhost:8080/api/1/item/'], $json['data']['rollbar']);
            $sentry = collect($json['data']['keys'])->firstWhere('kind', 'sentry');
            $this->assertStringContainsString($sentry['public_key'].'@localhost:8080', $sentry['dsn']);
        }

        [$exit, $json] = $this->runJson('rustybar:project:keys', ['project' => 'missing']);
        $this->assertSame(2, $exit);
        $this->assertSame('project_not_found', $json['errors'][0]['code']);
    }

    public function test_setup_url_has_the_json_envelope(): void
    {
        [$exit, $json] = $this->runJson('rustybar:setup-url');

        $this->assertSame(0, $exit);
        $this->assertFalse($json['data']['setup_needed']);
    }

    public function test_the_scheduler_writes_the_heartbeats(): void
    {
        $events = collect(app(Schedule::class)->events());

        $this->assertTrue($events->contains(fn ($event) => $event->description === 'rustybar:scheduler-heartbeat'));
        $this->assertTrue($events->contains(fn ($event) => $event->description === RecordQueueHeartbeat::class));
    }

    public function test_every_agent_command_accepts_json_and_no_interaction(): void
    {
        // rustybar:openapi is a build tool. It writes docs/api/openapi.yaml for
        // the repository, and its output is YAML, not the agent envelope.
        $commands = collect(Artisan::all())->filter(fn ($command, string $name): bool => str_starts_with($name, 'rustybar:') && $name !== 'rustybar:openapi');

        $this->assertGreaterThanOrEqual(13, $commands->count());

        foreach ($commands as $name => $command) {
            $this->assertTrue($command->getDefinition()->hasOption('json'), "{$name} has no --json");
            $this->assertTrue($command->getDefinition()->hasOption('no-interaction') || $command->getApplication()?->getDefinition()->hasOption('no-interaction'), "{$name} has no --no-interaction");
        }
    }
}
