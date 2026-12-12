<?php

namespace Tests\Feature\Mcp;

use App\Mcp\Admin\Tools\CreateApiTokenTool;
use App\Mcp\Admin\Tools\CreateProjectTool;
use App\Mcp\Admin\Tools\GetIngestHealthTool;
use App\Mcp\Admin\Tools\GetInstanceStatusTool;
use App\Mcp\Admin\Tools\GetQueueHealthTool;
use App\Mcp\Admin\Tools\GetSettingsTool;
use App\Mcp\Admin\Tools\InviteUserTool;
use App\Mcp\Admin\Tools\ListApiTokensTool;
use App\Mcp\Admin\Tools\ListProjectsTool;
use App\Mcp\Admin\Tools\ListUsersTool;
use App\Mcp\Admin\Tools\ReadRecentErrorsTool;
use App\Mcp\Admin\Tools\RetryFailedJobsTool;
use App\Mcp\Admin\Tools\RevokeApiTokenTool;
use App\Mcp\Admin\Tools\RunDoctorTool;
use App\Mcp\Admin\Tools\SendTestEmailTool;
use App\Mcp\Admin\Tools\SetSettingTool;
use App\Mcp\Servers\InstanceAdminServer;
use App\Models\Event;
use App\Models\Issue;
use App\Models\Organization;
use App\Models\OrganizationInvitation;
use App\Models\ProjectKey;
use App\Models\User;
use App\Support\TokenAbilities;
use Illuminate\Foundation\Testing\RefreshDatabase;
use Illuminate\Log\Events\MessageLogged;
use Illuminate\Support\Facades\DB;
use Illuminate\Support\Facades\Event as EventBus;
use Illuminate\Support\Facades\File;
use Illuminate\Support\Facades\Http;
use Illuminate\Support\Str;
use Laravel\Mcp\Server\Registrar;
use Laravel\Mcp\Server\Testing\TestResponse;
use Laravel\Sanctum\PersonalAccessToken;
use ReflectionClass;
use Tests\Concerns\CreatesOwner;
use Tests\TestCase;

class InstanceAdminToolsTest extends TestCase
{
    use CreatesOwner, RefreshDatabase;

    /**
     * The wire name and the annotations of each tool. A destructive tool must
     * also return a preview first (tested below).
     */
    private const TOOLS = [
        'get-instance-status' => ['readOnlyHint' => true, 'destructiveHint' => false],
        'run-doctor' => ['readOnlyHint' => true, 'destructiveHint' => false],
        'get-ingest-health' => ['readOnlyHint' => true, 'destructiveHint' => false],
        'list-projects' => ['readOnlyHint' => true, 'destructiveHint' => false],
        'create-project' => ['readOnlyHint' => false, 'destructiveHint' => false],
        'list-users' => ['readOnlyHint' => true, 'destructiveHint' => false],
        'invite-user' => ['readOnlyHint' => false, 'destructiveHint' => false],
        'list-api-tokens' => ['readOnlyHint' => true, 'destructiveHint' => false],
        'create-api-token' => ['readOnlyHint' => false, 'destructiveHint' => false],
        'revoke-api-token' => ['readOnlyHint' => false, 'destructiveHint' => true],
        'get-settings' => ['readOnlyHint' => true, 'destructiveHint' => false],
        'set-setting' => ['readOnlyHint' => false, 'destructiveHint' => true],
        'get-queue-health' => ['readOnlyHint' => true, 'destructiveHint' => false],
        'retry-failed-jobs' => ['readOnlyHint' => false, 'destructiveHint' => true],
        'read-recent-errors' => ['readOnlyHint' => true, 'destructiveHint' => false],
        'send-test-email' => ['readOnlyHint' => false, 'destructiveHint' => false],
    ];

    private User $owner;

    protected function setUp(): void
    {
        parent::setUp();
        Http::preventStrayRequests();
        Http::fake(['http://127.0.0.1:8081/healthz' => Http::response(['status' => 'ok', 'version' => '0.1.0', 'spool' => ['dropped' => 0]])]);
        $this->owner = $this->createOwner();
    }

    /**
     * @return array<string, mixed>
     */
    private function payload(TestResponse $response): array
    {
        $raw = (fn () => $this->response->toArray())->call($response);

        return json_decode($raw['result']['content'][0]['text'], true);
    }

    private function isError(TestResponse $response): bool
    {
        return (bool) ((fn () => $this->response->toArray())->call($response)['result']['isError'] ?? false);
    }

    public function test_the_stdio_server_is_registered_with_the_documented_handle(): void
    {
        $this->assertNotNull(app(Registrar::class)->getLocalServer('rustybar-admin'));
        $this->assertSame('rustybar-admin', InstanceAdminServer::HANDLE);
    }

    public function test_the_tool_list_and_the_annotations_are_the_contract(): void
    {
        $tools = (new ReflectionClass(InstanceAdminServer::class))->getProperty('tools')->getDefaultValue();
        $names = [];

        foreach ($tools as $class) {
            $tool = app($class);
            $names[] = $tool->name();
            $annotations = $tool->annotations();

            foreach (self::TOOLS[$tool->name()] ?? [] as $key => $value) {
                $this->assertSame($value, $annotations[$key] ?? null, "{$tool->name()} {$key}");
            }
        }

        $this->assertSame(array_keys(self::TOOLS), $names);
    }

    public function test_get_instance_status_returns_the_status_snapshot(): void
    {
        $data = $this->payload(InstanceAdminServer::tool(GetInstanceStatusTool::class));

        $this->assertTrue($data['owner_exists']);
        $this->assertTrue($data['database']['connected']);
        $this->assertSame('ok', $data['ingest']['status']);
        $this->assertSame(1, $data['projects_count']);
    }

    public function test_run_doctor_returns_checks_and_a_summary_and_runs_no_fix(): void
    {
        $data = $this->payload(InstanceAdminServer::tool(RunDoctorTool::class));

        $ids = array_column($data['checks'], 'id');
        $this->assertContains('ingest', $ids);
        $this->assertContains('spool', $ids);
        $this->assertSame(count($ids), array_sum($data['summary']));
        $this->assertArrayNotHasKey('fixed', $data['checks'][0]);
    }

    public function test_run_doctor_masks_a_token(): void
    {
        $token = ProjectKey::factory()->create()->public_key;
        $url = "http://127.0.0.1:8081/healthz?key={$token}";
        config(['rustybar.ingest.health_url' => $url]);
        Http::fake([$url => Http::failedConnection()]);

        $response = InstanceAdminServer::tool(RunDoctorTool::class);
        $raw = json_encode((fn () => $this->response->toArray())->call($response), JSON_UNESCAPED_UNICODE);
        $ingest = collect($this->payload($response)['checks'])->firstWhere('id', 'ingest');

        $this->assertStringNotContainsString($token, (string) $raw);
        $this->assertStringContainsString(substr($token, 0, 4).str_repeat('•', strlen($token) - 4), $ingest['message']);
    }

    public function test_get_ingest_health_returns_the_health_the_spool_and_the_event_rate(): void
    {
        $issue = Issue::factory()->create(['project_id' => $this->firstProject()->id]);
        Event::factory()->count(3)->create(['issue_id' => $issue->id, 'project_id' => $issue->project_id, 'received_at' => now()->subMinutes(2)]);

        $data = $this->payload(InstanceAdminServer::tool(GetIngestHealthTool::class));

        $this->assertSame('ok', $data['health']['status']);
        $this->assertSame(['dropped' => 0], $data['health']['details']['spool']);
        $this->assertSame(['path', 'exists', 'writable', 'bytes', 'files', 'limit_bytes', 'used_ratio'], array_keys($data['spool']));
        $this->assertSame(3, $data['events']['last_5_minutes']);
        $this->assertEquals(0.6, $data['events']['per_minute']);
        $this->assertSame(3, $data['events']['last_hour']);
    }

    public function test_list_projects_and_create_project_return_the_sdk_settings(): void
    {
        $projects = $this->payload(InstanceAdminServer::tool(ListProjectsTool::class))['projects'];
        $this->assertSame(['Shop'], array_column($projects, 'name'));
        $this->assertNotNull($projects[0]['dsn']);

        $created = $this->payload(InstanceAdminServer::tool(CreateProjectTool::class, ['name' => 'Billing API', 'platform' => 'php']));
        $this->assertSame('billing-api', $created['project']['slug']);
        $this->assertSame('php', $created['project']['platform']);
        $this->assertMatchesRegularExpression('/^[0-9a-f]{32}$/', $created['project']['rollbar']['access_token']);
        $this->assertSame('http://localhost:8080/api/1/', $created['project']['rollbar']['endpoint']);
        $this->assertSame('http://localhost:8080/api/1/item/', $projects[0]['rollbar']['item_url']);

        $this->assertTrue($this->isError(InstanceAdminServer::tool(CreateProjectTool::class, ['name' => 'X', 'organization' => 'nope'])));
        $this->assertTrue($this->isError(InstanceAdminServer::tool(CreateProjectTool::class, ['name' => 'X', 'platform' => 'Bad Platform'])));
    }

    public function test_list_users_returns_every_user(): void
    {
        User::factory()->create(['email' => 'other@example.com']);

        $users = $this->payload(InstanceAdminServer::tool(ListUsersTool::class))['users'];

        $this->assertSame(['owner@example.com', 'other@example.com'], array_column($users, 'email'));
    }

    public function test_invite_user_makes_an_organization_invitation_and_sends_the_link(): void
    {
        $data = $this->payload(InstanceAdminServer::tool(InviteUserTool::class, ['email' => 'New@Example.com', 'confirm' => true]));

        $this->assertSame('created', $data['status']);
        $this->assertSame('new@example.com', $data['email']);
        $this->assertSame('acme', $data['organization']['slug']);
        $this->assertSame('member', $data['role']);
        $this->assertStringStartsWith('http://localhost:8080/invitations/', $data['invite_url']);
        $this->assertNotNull($data['expires_at']);
        $this->assertTrue($data['email_sent']);
        $this->assertCount(1, app('mailer')->getSymfonyTransport()->messages());

        // The same invitation as the members page: no account until the person accepts.
        $this->assertFalse(User::query()->where('email', 'new@example.com')->exists());
        $invitation = OrganizationInvitation::findByToken(basename((string) parse_url($data['invite_url'], PHP_URL_PATH)));
        $this->assertNotNull($invitation);
        $this->assertSame('member', $invitation->role);
        $this->assertSame($this->owner->id, $invitation->invited_by_user_id);
        $this->assertTrue($invitation->isPending());

        $renewed = $this->payload(InstanceAdminServer::tool(InviteUserTool::class, ['email' => 'new@example.com', 'role' => 'admin', 'send_email' => false, 'confirm' => true]));
        $this->assertSame('renewed', $renewed['status']);
        $this->assertFalse($renewed['email_sent']);
        $this->assertSame(1, OrganizationInvitation::query()->where('email', 'new@example.com')->count());

        $again = InstanceAdminServer::tool(InviteUserTool::class, ['email' => 'owner@example.com', 'confirm' => true]);
        $this->assertTrue($this->isError($again));
        $again->assertSee('already_member');

        $this->assertTrue($this->isError(InstanceAdminServer::tool(InviteUserTool::class, ['email' => 'x@example.com', 'role' => 'owner'])));
    }

    public function test_invite_user_returns_a_preview_without_confirm(): void
    {
        $preview = $this->payload(InstanceAdminServer::tool(InviteUserTool::class, ['email' => 'New@Example.com', 'role' => 'admin']));

        $this->assertTrue($preview['confirm_required']);
        $this->assertSame('invite', $preview['preview']['action']);
        $this->assertSame('new@example.com', $preview['preview']['email']);
        $this->assertSame('admin', $preview['preview']['role']);
        $this->assertSame('acme', $preview['preview']['organization']['slug']);
        $this->assertTrue($preview['preview']['send_email']);
        $this->assertArrayNotHasKey('invite_url', $preview);
        $this->assertSame(0, OrganizationInvitation::query()->count());
        $this->assertCount(0, app('mailer')->getSymfonyTransport()->messages());

        // A member gets the error at once, not after the confirm.
        $member = InstanceAdminServer::tool(InviteUserTool::class, ['email' => 'owner@example.com']);
        $this->assertTrue($this->isError($member));
        $member->assertSee('already_member');
    }

    public function test_create_api_token_returns_a_preview_and_expires_in_90_days_by_default(): void
    {
        $preview = $this->payload(InstanceAdminServer::tool(CreateApiTokenTool::class, ['name' => 'agent']));

        $this->assertTrue($preview['confirm_required']);
        $this->assertSame('create', $preview['preview']['action']);
        $this->assertSame('owner@example.com', $preview['preview']['user']['email']);
        $this->assertSame(TokenAbilities::PRODUCT, $preview['preview']['abilities']);
        $this->assertSame(now()->addDays(90)->toDateString(), substr((string) $preview['preview']['expires_at'], 0, 10));
        $this->assertSame(0, PersonalAccessToken::query()->count());

        $data = $this->payload(InstanceAdminServer::tool(CreateApiTokenTool::class, ['name' => 'agent', 'confirm' => true]));
        $this->assertNotEmpty($data['token']['value']);
        $token = PersonalAccessToken::query()->sole();
        $this->assertSame(now()->addDays(90)->toDateString(), $token->expires_at?->toDateString());

        $short = $this->payload(InstanceAdminServer::tool(CreateApiTokenTool::class, ['name' => 'short', 'expires_in_days' => 7, 'confirm' => true]));
        $this->assertSame(now()->addDays(7)->toDateString(), substr((string) $short['token']['expires_at'], 0, 10));
    }

    public function test_token_tools_create_product_tokens_only_and_revoke_after_a_preview(): void
    {
        $data = $this->payload(InstanceAdminServer::tool(CreateApiTokenTool::class, ['name' => 'agent', 'confirm' => true]));
        $this->assertSame(TokenAbilities::PRODUCT, $data['token']['abilities']);
        $id = $data['token']['id'];

        $response = InstanceAdminServer::tool(CreateApiTokenTool::class, ['name' => 'ops', 'abilities' => [TokenAbilities::INSTANCE_ADMIN], 'confirm' => true]);
        $this->assertTrue($this->isError($response));

        $tokens = $this->payload(InstanceAdminServer::tool(ListApiTokensTool::class))['tokens'];
        $this->assertSame([$id], array_column($tokens, 'id'));
        $this->assertArrayNotHasKey('value', $tokens[0]);

        $preview = $this->payload(InstanceAdminServer::tool(RevokeApiTokenTool::class, ['token_id' => $id]));
        $this->assertTrue($preview['confirm_required']);
        $this->assertSame(1, PersonalAccessToken::query()->count());

        $done = $this->payload(InstanceAdminServer::tool(RevokeApiTokenTool::class, ['token_id' => $id, 'confirm' => true]));
        $this->assertSame('revoked', $done['status']);
        $this->assertSame(0, PersonalAccessToken::query()->count());
    }

    public function test_settings_change_only_through_the_allowlist_and_after_a_preview(): void
    {
        $settings = $this->payload(InstanceAdminServer::tool(GetSettingsTool::class));
        $this->assertSame(90, $settings['projects'][0]['settings']['event_retention_days']);
        $this->assertArrayHasKey('event_retention_days', $settings['allowed']);
        $this->assertSame('http://localhost:8080', $settings['read_only']['app_url']);

        $arguments = ['project' => 'shop', 'key' => 'event_retention_days', 'value' => '30'];
        $preview = $this->payload(InstanceAdminServer::tool(SetSettingTool::class, $arguments));
        $this->assertTrue($preview['confirm_required']);
        $this->assertSame(90, $this->firstProject()->event_retention_days);

        $changed = $this->payload(InstanceAdminServer::tool(SetSettingTool::class, $arguments + ['confirm' => true]));
        $this->assertSame(['previous' => 90, 'value' => 30, 'status' => 'changed'], array_intersect_key($changed, array_flip(['previous', 'value', 'status'])));
        $this->assertSame(30, $this->firstProject()->event_retention_days);

        $this->payload(InstanceAdminServer::tool(SetSettingTool::class, ['project' => 'shop', 'key' => 'rate_limit_per_minute', 'value' => 'none', 'confirm' => true]));
        $this->assertNull($this->firstProject()->rate_limit_per_minute);

        $this->assertTrue($this->isError(InstanceAdminServer::tool(SetSettingTool::class, ['project' => 'shop', 'key' => 'app_url', 'value' => 'http://evil.example.com', 'confirm' => true])));
        $this->assertTrue($this->isError(InstanceAdminServer::tool(SetSettingTool::class, ['project' => 'shop', 'key' => 'event_retention_days', 'value' => '0', 'confirm' => true])));
        $this->assertTrue($this->isError(InstanceAdminServer::tool(SetSettingTool::class, ['project' => 'missing', 'key' => 'scrub_defaults', 'value' => 'false', 'confirm' => true])));
    }

    public function test_queue_health_and_retry_failed_jobs_with_a_preview(): void
    {
        $uuid = (string) Str::uuid();
        DB::table('failed_jobs')->insert([
            'uuid' => $uuid,
            'connection' => 'database',
            'queue' => 'default',
            'payload' => json_encode(['displayName' => 'App\\Jobs\\Example', 'uuid' => $uuid]),
            'exception' => "RuntimeException: password=hunter2 failed\n#0 trace",
            'failed_at' => now(),
        ]);

        $health = $this->payload(InstanceAdminServer::tool(GetQueueHealthTool::class));
        $this->assertSame(1, $health['failed']['count']);
        $this->assertStringNotContainsString('hunter2', $health['failed']['newest'][0]['error']);

        $preview = $this->payload(InstanceAdminServer::tool(RetryFailedJobsTool::class, ['uuids' => [$uuid]]));
        $this->assertTrue($preview['confirm_required']);
        $this->assertSame(1, DB::table('failed_jobs')->count());

        $this->assertTrue($this->isError(InstanceAdminServer::tool(RetryFailedJobsTool::class, [])));
    }

    public function test_read_recent_errors_redacts_secrets(): void
    {
        $log = storage_path('logs/laravel.log');
        $before = File::exists($log) ? File::get($log) : null;
        File::put($log, '['.now()->format('Y-m-d H:i:s')."] testing.ERROR: Webhook failed with secret=abc123secret and Bearer 1|abcdefghijklmnopqrstuvwxyz\n");

        try {
            $data = $this->payload(InstanceAdminServer::tool(ReadRecentErrorsTool::class));
        } finally {
            $before === null ? File::delete($log) : File::put($log, $before);
        }

        $this->assertCount(1, $data['entries']);
        $this->assertStringNotContainsString('abc123secret', $data['entries'][0]['message']);
        $this->assertStringNotContainsString('abcdefghijklmnopqrstuvwxyz', $data['entries'][0]['message']);
    }

    public function test_send_test_email_sends_through_the_app_mailer_and_warns_on_a_new_install(): void
    {
        $data = $this->payload(InstanceAdminServer::tool(SendTestEmailTool::class, ['to' => 'inbox@example.com']));

        $this->assertTrue($data['sent']);
        $this->assertSame('inbox@example.com', $data['to']);
        $this->assertSame('array', $data['mailer']);
        $this->assertNotNull($data['note']);
        $messages = app('mailer')->getSymfonyTransport()->messages();
        $this->assertCount(1, $messages);
        $this->assertSame('inbox@example.com', $messages->first()->getEnvelope()->getRecipients()[0]->getAddress());

        $default = $this->payload(InstanceAdminServer::tool(SendTestEmailTool::class));
        $this->assertSame('owner@example.com', $default['to']);
    }

    public function test_each_call_writes_one_audit_line_with_no_secret(): void
    {
        $lines = [];
        EventBus::listen(MessageLogged::class, function (MessageLogged $event) use (&$lines): void {
            if ($event->message === 'mcp-admin call') {
                $lines[] = $event->context;
            }
        });

        InstanceAdminServer::tool(CreateApiTokenTool::class, ['name' => 'agent']);

        $this->assertCount(1, $lines);
        $this->assertSame('create-api-token', $lines[0]['tool']);
        $this->assertSame('stdio', $lines[0]['transport']);
        $this->assertTrue($lines[0]['ok']);
        $this->assertStringNotContainsString('|', json_encode($lines[0]));
    }

    public function test_the_http_admin_route_exists_only_when_enabled_and_takes_only_an_owner_admin_token(): void
    {
        $call = fn (string $token) => $this->withHeader('Authorization', "Bearer {$token}")
            ->postJson('/mcp/admin', ['jsonrpc' => '2.0', 'id' => 1, 'method' => 'tools/list']);

        $admin = $this->owner->createToken('ops', [TokenAbilities::INSTANCE_ADMIN], now()->addDay())->plainTextToken;
        $call($admin)->assertNotFound();

        config(['mcp.admin_enabled' => true]);
        $this->reloadAiRoutes();

        $call($admin)->assertOk()->assertJsonPath('result.tools.0.name', 'get-instance-status');
        $this->app['auth']->forgetGuards();

        $product = $this->owner->createToken('agent')->plainTextToken;
        $call($product)->assertForbidden();
        $this->app['auth']->forgetGuards();

        $member = User::factory()->create();
        $member->organizations()->attach(Organization::query()->first()->id, ['role' => Organization::ROLE_MEMBER]);
        $memberAdmin = $member->createToken('ops', [TokenAbilities::INSTANCE_ADMIN], now()->addDay())->plainTextToken;
        $call($memberAdmin)->assertForbidden();
    }

    public function test_the_product_route_refuses_an_admin_token(): void
    {
        $admin = $this->owner->createToken('ops', [TokenAbilities::INSTANCE_ADMIN], now()->addDay())->plainTextToken;

        $this->withHeader('Authorization', "Bearer {$admin}")
            ->postJson('/mcp', ['jsonrpc' => '2.0', 'id' => 1, 'method' => 'tools/list'])
            ->assertForbidden();
    }

    private function reloadAiRoutes(): void
    {
        require base_path('routes/ai.php');
        $this->app['router']->getRoutes()->refreshNameLookups();
        $this->app['router']->getRoutes()->refreshActionLookups();
    }
}
