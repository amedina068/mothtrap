<?php

namespace Tests\Feature\Auth;

use App\Models\User;
use Illuminate\Foundation\Testing\RefreshDatabase;
use Inertia\Testing\AssertableInertia as Assert;
use Tests\TestCase;

/**
 * rustybar has no public sign-up. The setup page creates the owner. After
 * that, new users join by invitation only.
 */
class RegistrationTest extends TestCase
{
    use RefreshDatabase;

    public function test_the_register_page_answers_404_after_the_owner_exists(): void
    {
        User::factory()->create();

        $this->get('/register')->assertNotFound();
    }

    public function test_a_post_to_register_creates_no_user(): void
    {
        User::factory()->create();

        $this->post('/register', [
            'name' => 'Stranger',
            'email' => 'stranger@example.com',
            'password' => 'a-long-secret-password',
            'password_confirmation' => 'a-long-secret-password',
        ])->assertNotFound();

        $this->assertGuest();
        $this->assertSame(1, User::query()->count());
    }

    public function test_the_register_page_goes_to_setup_while_no_user_exists(): void
    {
        $this->get('/register')->assertRedirect('/setup');
        $this->post('/register')->assertRedirect('/setup');
    }

    public function test_the_login_page_has_no_sign_up_link(): void
    {
        User::factory()->create();

        $this->get('/login')
            ->assertOk()
            ->assertInertia(fn (Assert $page) => $page
                ->component('auth/Login')
                ->missing('canRegister'));

        $this->assertFileDoesNotExist(resource_path('js/pages/auth/Register.vue'));
        $this->assertStringNotContainsString('Sign up', (string) file_get_contents(resource_path('js/pages/auth/Login.tsx')));
    }
}
