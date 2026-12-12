<?php

namespace Tests\Feature\Auth;

use App\Models\User;
use Illuminate\Foundation\Testing\RefreshDatabase;
use Inertia\Testing\AssertableInertia as Assert;
use Laravel\Fortify\Features;
use Tests\TestCase;

class TwoFactorChallengeTest extends TestCase
{
    use RefreshDatabase;

    protected function setUp(): void
    {
        parent::setUp();

        $this->skipUnlessFortifyHas(Features::twoFactorAuthentication());
    }

    public function test_two_factor_challenge_redirects_to_login_when_not_authenticated(): void
    {
        $response = $this->get(route('two-factor.login'));

        $response->assertRedirect(route('login'));
    }

    public function test_two_factor_challenge_can_be_rendered(): void
    {
        Features::twoFactorAuthentication([
            'confirm' => true,
            'confirmPassword' => true,
        ]);

        $user = User::factory()->withTwoFactor()->create();

        $this->post(route('login'), [
            'email' => $user->email,
            'password' => 'password',
        ]);

        $this->get(route('two-factor.login'))
            ->assertOk()
            ->assertInertia(fn (Assert $page) => $page
                ->component('auth/TwoFactorChallenge'),
            );
    }

    public function test_the_two_factor_challenge_is_throttled(): void
    {
        $this->startChallenge();

        foreach (range(1, 5) as $attempt) {
            $this->post(route('two-factor.login.store'), ['code' => '000000'])
                ->assertSessionHasErrors('code');
        }

        $this->post(route('two-factor.login.store'), ['code' => '000000'])
            ->assertTooManyRequests();
        $this->assertGuest();
    }

    public function test_the_recovery_code_challenge_is_throttled(): void
    {
        $this->startChallenge();

        foreach (range(1, 5) as $attempt) {
            $this->post(route('two-factor.login.store'), ['recovery_code' => 'wrong-code'])
                ->assertSessionHasErrors('recovery_code');
        }

        $this->post(route('two-factor.login.store'), ['recovery_code' => 'recovery-code-1'])
            ->assertTooManyRequests();
        $this->assertGuest();
    }

    /**
     * Sign in with the password of a user with two-factor authentication, so
     * that the session waits for the challenge.
     */
    private function startChallenge(): void
    {
        $user = User::factory()->withTwoFactor()->create([
            // A valid base32 secret, so that a wrong code fails the check.
            'two_factor_secret' => encrypt('JBSWY3DPEHPK3PXP'),
        ]);

        $this->post(route('login.store'), [
            'email' => $user->email,
            'password' => 'password',
        ])->assertRedirect(route('two-factor.login'));
    }
}
