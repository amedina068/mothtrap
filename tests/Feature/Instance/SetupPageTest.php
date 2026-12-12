<?php

namespace Tests\Feature\Instance;

use App\Models\Organization;
use App\Models\Project;
use App\Models\User;
use App\Support\Instance\LoginLink;
use App\Support\InstanceSetup;
use Illuminate\Foundation\Testing\RefreshDatabase;
use Inertia\Testing\AssertableInertia as Assert;
use Tests\TestCase;

class SetupPageTest extends TestCase
{
    use RefreshDatabase;

    /**
     * @param  array<string, string>  $overrides
     * @return array<string, string>
     */
    private function form(array $overrides = []): array
    {
        return $overrides + [
            'token' => InstanceSetup::token(),
            'name' => 'Ada Owner',
            'email' => 'ada@example.com',
            'password' => 'a-long-secret-password',
            'password_confirmation' => 'a-long-secret-password',
            'organization' => 'Acme',
            'project' => 'Backend',
        ];
    }

    public function test_the_page_with_the_token_shows_the_form(): void
    {
        $this->get('/setup?token='.InstanceSetup::token())
            ->assertOk()
            ->assertInertia(fn (Assert $page) => $page
                ->component('auth/Setup')
                ->where('tokenIsValid', true)
                ->where('token', InstanceSetup::token()));
    }

    public function test_a_wrong_token_does_not_show_the_form(): void
    {
        $this->get('/setup?token=wrong')
            ->assertOk()
            ->assertInertia(fn (Assert $page) => $page
                ->where('tokenIsValid', false)
                ->where('tokenWasWrong', true)
                ->where('token', ''));
    }

    public function test_the_entry_pages_go_to_setup_while_no_user_exists(): void
    {
        $this->get('/')->assertRedirect('/setup');
        $this->get('/login')->assertRedirect('/setup');
    }

    public function test_the_form_creates_the_owner_the_organization_and_the_project(): void
    {
        $response = $this->post('/setup', $this->form());

        $response->assertRedirect(route('projects.first-event', Project::query()->sole()));

        $owner = User::query()->sole();
        $this->assertAuthenticatedAs($owner);
        $this->assertTrue($owner->is_owner);
        $this->assertSame('Acme', Organization::query()->sole()->name);
        $this->assertSame('owner', $owner->organizations()->sole()->pivot->role);
        $this->assertSame('Backend', Project::query()->sole()->name);
        $this->assertSame(3, Project::query()->sole()->keys()->count());
    }

    public function test_the_form_refuses_a_wrong_token(): void
    {
        $this->post('/setup', $this->form(['token' => 'wrong']))->assertSessionHasErrors('token');

        $this->assertSame(0, User::query()->count());
    }

    public function test_the_page_closes_after_the_setup(): void
    {
        User::factory()->create();

        $this->get('/setup?token='.InstanceSetup::token())->assertRedirect('/login');
        $this->post('/setup', $this->form())->assertNotFound();
    }

    public function test_the_login_link_logs_in_one_time(): void
    {
        $user = User::factory()->create();
        $url = LoginLink::create($user);
        $path = (string) parse_url($url, PHP_URL_PATH).'?'.parse_url($url, PHP_URL_QUERY);

        $this->get($path)->assertRedirect(config('fortify.home'));
        $this->assertAuthenticatedAs($user);

        auth()->logout();
        $this->get($path)->assertRedirect('/login');
        $this->assertGuest();
    }
}
