<?php

namespace Tests\Feature\Auth;

use App\Models\User;
use Illuminate\Foundation\Testing\RefreshDatabase;
use Illuminate\Support\Facades\RateLimiter;
use Inertia\Testing\AssertableInertia;
use Laravel\Fortify\Features;
use Tests\TestCase;

class AuthenticationTest extends TestCase
{
    use RefreshDatabase;

    public function test_login_screen_can_be_rendered()
    {
        // A new instance sends /login to the setup page.
        User::factory()->create();

        $response = $this->get(route('login'));

        $response->assertOk()
            ->assertInertia(fn (AssertableInertia $page) => $page
                ->component('auth/Login')
                ->where('canResetPassword', true));
    }

    public function test_users_can_authenticate_using_the_login_screen()
    {
        $user = User::factory()->create();

        $response = $this->post(route('login.store'), [
            'email' => $user->email,
            'password' => 'password',
        ]);

        $this->assertAuthenticated();
        $response->assertRedirect(route('dashboard', absolute: false));
    }

    public function test_users_with_two_factor_enabled_are_redirected_to_two_factor_challenge()
    {
        $this->skipUnlessFortifyHas(Features::twoFactorAuthentication());

        Features::twoFactorAuthentication([
            'confirm' => true,
            'confirmPassword' => true,
        ]);

        $user = User::factory()->withTwoFactor()->create();

        $response = $this->post(route('login'), [
            'email' => $user->email,
            'password' => 'password',
        ]);

        $response->assertRedirect(route('two-factor.login'));
        $response->assertSessionHas('login.id', $user->id);
        $this->assertGuest();
    }

    public function test_users_can_not_authenticate_with_invalid_password()
    {
        $user = User::factory()->create();

        $this->from(route('login'))->post(route('login.store'), [
            'email' => $user->email,
            'password' => 'wrong-password',
        ])->assertRedirect(route('login'))->assertSessionHasErrors('email');

        $this->assertGuest();
    }

    public function test_users_can_logout()
    {
        $user = User::factory()->create();

        $response = $this->actingAs($user)->post(route('logout'));

        $response->assertRedirect(route('home'));

        $this->assertGuest();
    }

    public function test_log_out_clears_the_browser_history()
    {
        $user = User::factory()->create();

        $this->actingAs($user)->post(route('logout'))->assertRedirect(route('home'));

        // The next page tells the browser to drop the history of the session,
        // so Back does not show the pages of the signed-in user.
        $page = AssertableInertia::fromTestResponse($this->followingRedirects()->get(route('home')))->toArray();
        $this->assertSame('auth/Login', $page['component']);
        $this->assertTrue($page['clearHistory'] ?? false);
    }

    public function test_the_sixth_wrong_password_shows_the_lockout_message_on_the_email_field()
    {
        $user = User::factory()->create();

        for ($i = 0; $i < 5; $i++) {
            $this->from(route('login'))->post(route('login.store'), ['email' => $user->email, 'password' => 'wrong-password'])
                ->assertRedirect(route('login'))
                ->assertSessionHasErrors(['email' => 'These credentials do not match our records.']);
        }

        $response = $this->from(route('login'))->post(route('login.store'), [
            'email' => $user->email,
            'password' => 'wrong-password',
        ]);

        $response->assertRedirect(route('login'));
        $response->assertSessionHasErrors('email');
        $this->assertMatchesRegularExpression(
            '/^Too many login attempts\. Please try again in \d+ seconds\.$/',
            (string) session('errors')->first('email'),
        );
        $response->assertSessionHasInput('email', $user->email);
        $response->assertSessionMissing('_old_input.password');
        $this->assertGuest();
    }

    public function test_a_json_login_lockout_answers_422_with_the_message()
    {
        $user = User::factory()->create();

        RateLimiter::increment(md5('login'.implode('|', [$user->email, '127.0.0.1'])), amount: 5);

        $this->postJson(route('login.store'), ['email' => $user->email, 'password' => 'wrong-password'])
            ->assertUnprocessable()
            ->assertJsonPath('errors.email.0', fn (string $message) => preg_match('/^Too many login attempts\. Please try again in \d+ seconds\.$/', $message) === 1);
    }

    public function test_the_lockout_ends_after_the_wait_and_does_not_block_another_email()
    {
        $user = User::factory()->create();
        $other = User::factory()->create();

        RateLimiter::increment(md5('login'.implode('|', [$user->email, '127.0.0.1'])), amount: 5);

        $this->post(route('login.store'), ['email' => $other->email, 'password' => 'password'])
            ->assertRedirect(route('dashboard', absolute: false));
        $this->assertAuthenticatedAs($other);
        $this->post(route('logout'));

        $this->post(route('login.store'), ['email' => $user->email, 'password' => 'password'])
            ->assertSessionHasErrors('email');
        $this->assertGuest();

        $this->travel(61)->seconds();

        $this->post(route('login.store'), ['email' => $user->email, 'password' => 'password'])
            ->assertRedirect(route('dashboard', absolute: false));
        $this->assertAuthenticatedAs($user);
    }
}
