<?php

namespace Tests\Feature\Agent;

use App\Http\Middleware\EnsureTokenAbility;
use App\Models\User;
use App\Support\TokenAbilities;
use Illuminate\Foundation\Testing\RefreshDatabase;
use Laravel\Sanctum\PersonalAccessToken;
use Tests\Concerns\CreatesOwner;
use Tests\Concerns\RunsJsonCommands;
use Tests\TestCase;

class TokenCommandsTest extends TestCase
{
    use CreatesOwner, RefreshDatabase, RunsJsonCommands;

    private User $owner;

    protected function setUp(): void
    {
        parent::setUp();
        $this->owner = $this->createOwner();
    }

    public function test_create_gives_the_first_owner_every_product_ability_by_default(): void
    {
        [$exit, $json] = $this->runJson('rustybar:token:create', ['--name' => 'agent']);

        $this->assertSame(0, $exit);
        $token = $json['data']['token'];
        $this->assertSame(TokenAbilities::PRODUCT, $token['abilities']);
        $this->assertSame(['id' => $this->owner->id, 'email' => 'owner@example.com'], $token['user']);
        $this->assertNull($token['expires_at']);
        $this->assertTrue(PersonalAccessToken::findToken($token['value'])->tokenable->is($this->owner));
    }

    public function test_create_accepts_a_list_of_abilities_and_an_expiry(): void
    {
        [$exit, $json] = $this->runJson('rustybar:token:create', [
            '--name' => 'reader',
            '--abilities' => 'issues:read, projects:read',
            '--expires' => '30d',
        ]);

        $this->assertSame(0, $exit);
        $this->assertSame(['issues:read', 'projects:read'], $json['data']['token']['abilities']);
        $this->assertNotNull($json['data']['token']['expires_at']);
    }

    public function test_a_write_ability_also_gets_its_read_ability(): void
    {
        [, $json] = $this->runJson('rustybar:token:create', ['--name' => 'writer', '--abilities' => 'issues:write']);

        $this->assertSame(['issues:read', 'issues:write'], $json['data']['token']['abilities']);
    }

    public function test_create_refuses_an_unknown_or_an_admin_ability_and_a_bad_expiry(): void
    {
        $cases = [
            [['--name' => 'ops', '--abilities' => 'instance_admin,issues:read'], 'other abilities'],
            [['--name' => 'ops', '--abilities' => 'admin'], 'Unknown ability'],
            [['--name' => 'ops', '--abilities' => '*'], 'Unknown ability'],
            [['--name' => 'ops', '--abilities' => 'instance_admin', '--user' => User::factory()->create()->email], 'owner'],
            [['--name' => 'ops', '--abilities' => 'instance_admin', '--expires' => '30d'], '7 days'],
            [['--name' => 'ops', '--expires' => 'soon'], 'not valid'],
            [['--name' => 'ops', '--expires' => '2001-01-01'], 'future'],
        ];

        foreach ($cases as [$parameters, $text]) {
            [$exit, $json] = $this->runJson('rustybar:token:create', $parameters);

            $this->assertSame(2, $exit, $text);
            $this->assertSame('invalid_token_request', $json['errors'][0]['code']);
            $this->assertStringContainsString($text, $json['errors'][0]['message']);
        }

        $this->assertDatabaseCount('personal_access_tokens', 0);
    }

    public function test_an_instance_admin_token_is_for_an_owner_only_and_expires_soon(): void
    {
        [$exit, $json] = $this->runJson('rustybar:token:create', ['--name' => 'ops', '--abilities' => 'instance_admin']);

        $this->assertSame(0, $exit);
        $this->assertSame(['instance_admin'], $json['data']['token']['abilities']);
        $this->assertNotNull($json['data']['token']['expires_at']);
    }

    public function test_create_needs_a_name_and_a_known_user(): void
    {
        [$exit, $json] = $this->runJson('rustybar:token:create', []);
        $this->assertSame(2, $exit);
        $this->assertSame('missing_option', $json['errors'][0]['code']);

        [$exit, $json] = $this->runJson('rustybar:token:create', ['--name' => 'x', '--user' => 'nobody@example.com']);
        $this->assertSame(2, $exit);
        $this->assertSame('user_not_found', $json['errors'][0]['code']);
    }

    public function test_list_never_shows_a_token_value(): void
    {
        $plain = $this->owner->createToken('agent', ['issues:read'])->plainTextToken;
        User::factory()->create()->createToken('other', ['projects:read']);

        [$exit, $json, $raw] = $this->runJson('rustybar:token:list');

        $this->assertSame(0, $exit);
        $this->assertCount(2, $json['data']['tokens']);
        $this->assertSame(['id', 'name', 'user', 'abilities', 'last_used_at', 'expires_at', 'created_at'], array_keys($json['data']['tokens'][0]));
        $this->assertStringNotContainsString(explode('|', $plain)[1], $raw);

        [, $json] = $this->runJson('rustybar:token:list', ['--user' => 'owner@example.com']);
        $this->assertSame(['agent'], array_column($json['data']['tokens'], 'name'));

        [$exit] = $this->runJson('rustybar:token:list', ['--user' => 'nobody@example.com']);
        $this->assertSame(2, $exit);
    }

    public function test_revoke_refuses_an_id_that_no_token_has(): void
    {
        $token = $this->owner->createToken('agent', ['issues:read']);

        [$exit, $json] = $this->runJson('rustybar:token:revoke', ['id' => (string) $token->accessToken->id]);
        $this->assertSame(0, $exit);
        $this->assertSame('revoked', $json['data']['status']);
        $this->assertDatabaseCount('personal_access_tokens', 0);

        // A script must see a mistyped id or a second run as a failure, not as a revoke.
        foreach ([(string) $token->accessToken->id, '9999'] as $id) {
            [$exit, $json] = $this->runJson('rustybar:token:revoke', ['id' => $id]);
            $this->assertSame(2, $exit);
            $this->assertFalse($json['ok']);
            $this->assertSame('token_not_found', $json['errors'][0]['code']);
            $this->assertStringContainsString("No token has the id {$id}.", $json['errors'][0]['message']);
        }

        [$exit, $json] = $this->runJson('rustybar:token:revoke', ['id' => 'abc']);
        $this->assertSame(2, $exit);
        $this->assertSame('invalid_id', $json['errors'][0]['code']);
    }

    public function test_the_api_routes_use_only_the_product_abilities(): void
    {
        $abilities = collect(app('router')->getRoutes()->getRoutes())
            ->flatMap(fn ($route) => $route->gatherMiddleware())
            ->filter(fn ($middleware) => is_string($middleware) && str_starts_with($middleware, EnsureTokenAbility::class.':'))
            ->map(fn (string $middleware) => substr($middleware, strlen(EnsureTokenAbility::class) + 1))
            ->unique()->sort()->values()->all();

        $this->assertNotEmpty($abilities);
        $this->assertSame([], array_diff($abilities, TokenAbilities::PRODUCT));
        $this->assertSame([], array_diff(TokenAbilities::PRODUCT, $abilities));
    }

    public function test_the_api_and_the_mcp_server_answer_the_same_for_each_token(): void
    {
        $project = $this->firstProject();
        $cases = [
            'full access (*)' => [['*'], 200],
            'empty list' => [[], 200],
            'projects:read' => [['projects:read'], 200],
            'issues:read only' => [['issues:read'], 403],
            'instance_admin' => [[TokenAbilities::INSTANCE_ADMIN], 403],
        ];

        foreach ($cases as $label => [$abilities, $status]) {
            $token = $this->owner->createToken($label, $abilities);

            $this->withHeader('Authorization', 'Bearer '.$token->plainTextToken)
                ->getJson("/api/v1/projects/{$project->id}")
                ->assertStatus($status);
            $this->app['auth']->forgetGuards();

            $this->assertSame($status === 200, TokenAbilities::allows($token->accessToken, TokenAbilities::PROJECTS_READ), $label);
        }
    }

    public function test_the_abilities_class_answers_for_a_full_access_token(): void
    {
        $star = $this->owner->createToken('legacy')->accessToken;
        $reader = $this->owner->createToken('reader', ['issues:read'])->accessToken;
        $admin = $this->owner->createToken('ops', [TokenAbilities::INSTANCE_ADMIN])->accessToken;

        $this->assertTrue(TokenAbilities::allows($star, TokenAbilities::ISSUES_WRITE));
        $this->assertTrue(TokenAbilities::allows($reader, TokenAbilities::ISSUES_READ));
        $this->assertFalse(TokenAbilities::allows($reader, TokenAbilities::ISSUES_WRITE));
        // An admin token opens no product tool, and a full access token opens no admin route.
        $this->assertFalse(TokenAbilities::allows($admin, TokenAbilities::ISSUES_READ));
        $this->assertFalse(TokenAbilities::isInstanceAdmin($star));
        $this->assertTrue(TokenAbilities::isInstanceAdmin($admin));
    }
}
