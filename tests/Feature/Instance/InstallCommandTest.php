<?php

namespace Tests\Feature\Instance;

use App\Models\Organization;
use App\Models\Project;
use App\Models\User;
use Illuminate\Foundation\Testing\RefreshDatabase;
use Tests\Concerns\RunsJsonCommands;
use Tests\TestCase;

class InstallCommandTest extends TestCase
{
    use RefreshDatabase, RunsJsonCommands;

    public function test_it_creates_the_owner_the_organization_and_a_first_project(): void
    {
        [$exitCode, $json] = $this->runJson('rustybar:install', [
            '--name' => 'Test',
            '--email' => 'test@example.com',
            '--organization' => 'Acme',
        ]);

        $this->assertSame(0, $exitCode);
        $this->assertSame('created', $json['data']['status']);

        $owner = User::query()->where('email', 'test@example.com')->firstOrFail();
        $this->assertTrue($owner->is_owner);
        $this->assertNotNull($owner->email_verified_at);

        $organization = Organization::query()->sole();
        $this->assertSame('Acme', $organization->name);
        $this->assertSame('acme', $organization->slug);
        $this->assertSame('owner', $owner->organizations()->sole()->pivot->role);

        $project = Project::query()->sole();
        $this->assertSame($organization->id, $project->organization_id);
        $this->assertSame(['rollbar', 'rollbar', 'sentry'], $project->keys()->orderBy('kind')->pluck('kind')->all());

        $this->assertSame(['id' => $owner->id, 'name' => 'Test', 'email' => 'test@example.com'], $json['data']['owner']);
        $this->assertSame(['id' => $organization->id, 'name' => 'Acme', 'slug' => 'acme'], $json['data']['organization']);
        $this->assertSame($project->id, $json['data']['project']['id']);
        $this->assertMatchesRegularExpression('#^http://[0-9a-f]{32}@localhost:8080/'.$project->id.'$#', $json['data']['project']['dsn']);
        // rollbar-php, rollbar-laravel and pyrollbar add item/ to the endpoint. rollbar.js takes the full item URL.
        $this->assertSame('http://localhost:8080/api/1/', $json['data']['project']['rollbar']['endpoint']);
        $this->assertSame('http://localhost:8080/api/1/item/', $json['data']['project']['rollbar']['item_url']);
        $this->assertMatchesRegularExpression('/^[0-9a-f]{32}$/', $json['data']['project']['rollbar']['access_token']);
        $this->assertArrayNotHasKey('rollbar_endpoint', $json['data']['project']);
        $this->assertStringStartsWith('http://localhost:8080/login/link/', $json['data']['login_url']);
        $this->assertSame('http://localhost:8080', $json['data']['app_url']);
    }

    public function test_a_second_run_returns_exists_and_creates_nothing(): void
    {
        [$first] = $this->runJson('rustybar:install', ['--name' => 'Test', '--email' => 'test@example.com']);
        [$exitCode, $json] = $this->runJson('rustybar:install', ['--name' => 'Other', '--email' => 'other@example.com']);

        $this->assertSame(0, $first);
        $this->assertSame(0, $exitCode);
        $this->assertSame('exists', $json['data']['status']);
        $this->assertSame('test@example.com', $json['data']['owner']['email']);
        $this->assertNotNull($json['data']['project']);
        $this->assertSame(1, User::query()->count());
        $this->assertSame(1, Organization::query()->count());
        $this->assertSame(1, Project::query()->count());
    }

    public function test_the_default_organization_and_project_names(): void
    {
        [, $json] = $this->runJson('rustybar:install', ['--name' => 'Test', '--email' => 'test@example.com']);

        $this->assertSame('My organization', $json['data']['organization']['name']);
        $this->assertSame('My first project', $json['data']['project']['name']);
    }

    public function test_prepare_creates_no_account(): void
    {
        [$exitCode, $json] = $this->runJson('rustybar:install', ['--prepare' => true]);

        $this->assertSame(0, $exitCode);
        $this->assertSame('prepared', $json['data']['status']);
        $this->assertArrayHasKey('storage_link', $json['data']['prepared']);
        $this->assertSame(0, User::query()->count());
    }

    public function test_missing_options_are_bad_input(): void
    {
        [$exitCode, $json] = $this->runJson('rustybar:install', ['--name' => 'Test']);

        $this->assertSame(2, $exitCode);
        $this->assertSame('missing_option', $json['errors'][0]['code']);
        $this->assertSame(0, User::query()->count());
    }

    public function test_an_invalid_email_is_bad_input(): void
    {
        [$exitCode, $json] = $this->runJson('rustybar:install', ['--name' => 'Test', '--email' => 'not-an-email']);

        $this->assertSame(2, $exitCode);
        $this->assertSame('invalid_input', $json['errors'][0]['code']);
        $this->assertSame(0, User::query()->count());
        $this->assertSame(0, Organization::query()->count());
    }

    public function test_users_without_an_owner_are_a_conflict(): void
    {
        User::factory()->create();

        [$exitCode, $json] = $this->runJson('rustybar:install', ['--name' => 'Test', '--email' => 'test@example.com']);

        $this->assertSame(3, $exitCode);
        $this->assertSame('users_without_owner', $json['errors'][0]['code']);
    }

    public function test_the_text_output_shows_the_login_link_and_the_dsn(): void
    {
        $this->artisan('rustybar:install', ['--name' => 'Test', '--email' => 'test@example.com'])
            ->expectsOutputToContain('/login/link/')
            ->expectsOutputToContain('@localhost:8080/')
            ->assertSuccessful();
    }
}
