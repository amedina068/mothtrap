<?php

namespace Tests\Feature\Auth;

use App\Models\User;
use App\Support\Instance\LoginLink;
use Illuminate\Foundation\Testing\RefreshDatabase;
use Illuminate\Support\Facades\Event;
use Illuminate\Support\Facades\Password;
use Laravel\Fortify\Events\TwoFactorAuthenticationChallenged;
use Laravel\Fortify\Features;
use PragmaRX\Google2FA\Google2FA;
use Tests\TestCase;

/**
 * The one-time login link of `rustybar:install` and `rustybar:demo` must not
 * skip two-factor authentication. A user with two-factor on gets the same
 * challenge as a password login.
 */
class LoginLinkTwoFactorTest extends TestCase
{
    use RefreshDatabase;

    private const SECRET = 'JBSWY3DPEHPK3PXP';

    protected function setUp(): void
    {
        parent::setUp();

        $this->skipUnlessFortifyHas(Features::twoFactorAuthentication());
    }

    public function test_the_link_sends_a_user_with_two_factor_to_the_challenge(): void
    {
        Event::fake([TwoFactorAuthenticationChallenged::class]);
        $user = $this->userWithTwoFactor();

        $this->get($this->linkPath($user))
            ->assertRedirect(route('two-factor.login'))
            ->assertSessionHas('login.id', $user->id)
            ->assertSessionHas('login.remember', false);

        $this->assertGuest();
        Event::assertDispatched(TwoFactorAuthenticationChallenged::class);
    }

    public function test_the_link_makes_a_new_session_id_before_the_challenge(): void
    {
        $user = $this->userWithTwoFactor();
        $cookie = (string) config('session.cookie');
        $before = $this->get('/login')->getCookie($cookie)?->getValue();
        $this->assertNotNull($before);

        $after = $this->withCookie($cookie, $before)
            ->get($this->linkPath($user))
            ->assertRedirect(route('two-factor.login'))
            ->getCookie($cookie)?->getValue();

        $this->assertNotNull($after);
        $this->assertNotSame($before, $after);
    }

    public function test_a_signed_in_user_stays_signed_in_after_the_link_of_another_user(): void
    {
        $signedIn = User::factory()->create();
        $other = $this->userWithTwoFactor();

        $this->actingAs($signedIn)
            ->get($this->linkPath($other))
            ->assertRedirect(route('two-factor.login'));
        $this->assertAuthenticatedAs($signedIn);

        // The challenge page is for guests only, so it sends the user away.
        $this->get(route('two-factor.login'))->assertRedirect(config('fortify.home'));
        $this->assertAuthenticatedAs($signedIn);
    }

    public function test_the_right_code_logs_in_after_the_link(): void
    {
        $user = $this->userWithTwoFactor();

        $this->get($this->linkPath($user))->assertRedirect(route('two-factor.login'));

        $this->post(route('two-factor.login.store'), ['code' => app(Google2FA::class)->getCurrentOtp(self::SECRET)])
            ->assertRedirect(config('fortify.home'));

        $this->assertAuthenticatedAs($user);
    }

    public function test_a_wrong_code_after_the_link_does_not_log_in(): void
    {
        $user = $this->userWithTwoFactor();

        $this->get($this->linkPath($user))->assertRedirect(route('two-factor.login'));

        $this->post(route('two-factor.login.store'), ['code' => '000000'])
            ->assertSessionHasErrors('code');

        $this->assertGuest();
        $this->get(config('fortify.home'))->assertRedirect(route('login'));
    }

    public function test_the_link_does_not_work_again_after_the_challenge(): void
    {
        $user = $this->userWithTwoFactor();
        $path = $this->linkPath($user);

        $this->get($path)->assertRedirect(route('two-factor.login'));
        $this->post(route('two-factor.login.store'), ['code' => app(Google2FA::class)->getCurrentOtp(self::SECRET)]);
        $this->assertAuthenticatedAs($user);

        auth()->logout();
        $this->flushSession();

        $this->get($path)->assertRedirect('/login')->assertSessionHasErrors('email');
        $this->assertGuest();
        $this->get(route('two-factor.login'))->assertRedirect(route('login'));
    }

    public function test_the_link_logs_in_a_user_with_unconfirmed_two_factor(): void
    {
        // Fortify asks for a code only after the user confirms the setup.
        $user = User::factory()->create([
            'two_factor_secret' => encrypt(self::SECRET),
            'two_factor_confirmed_at' => null,
        ]);

        $this->get($this->linkPath($user))->assertRedirect(config('fortify.home'));

        $this->assertAuthenticatedAs($user);
    }

    public function test_the_password_link_without_the_reset_flag_keeps_the_challenge(): void
    {
        $user = $this->userWithTwoFactor();

        $this->artisan('rustybar:user:password', ['email' => $user->email, '--json' => true])->assertExitCode(0);
        $this->assertNotNull($user->fresh()->two_factor_secret);

        $token = Password::broker()->createToken($user);
        $this->post(route('password.update'), [
            'token' => $token,
            'email' => $user->email,
            'password' => 'a-new-password-123',
            'password_confirmation' => 'a-new-password-123',
        ])->assertRedirect(route('login'));
        $this->assertGuest();

        $this->post(route('login.store'), ['email' => $user->email, 'password' => 'a-new-password-123'])
            ->assertRedirect(route('two-factor.login'));
        $this->assertGuest();
    }

    public function test_the_reset_flag_turns_off_the_challenge(): void
    {
        $user = $this->userWithTwoFactor();

        $this->artisan('rustybar:user:password', ['email' => $user->email, '--reset-two-factor' => true, '--json' => true])->assertExitCode(0);

        $this->post(route('login.store'), ['email' => $user->email, 'password' => 'password'])
            ->assertRedirect(config('fortify.home'));
        $this->assertAuthenticatedAs($user);
    }

    private function userWithTwoFactor(): User
    {
        return User::factory()->withTwoFactor()->create([
            'two_factor_secret' => encrypt(self::SECRET),
        ]);
    }

    private function linkPath(User $user): string
    {
        $url = LoginLink::create($user);

        return (string) parse_url($url, PHP_URL_PATH).'?'.parse_url($url, PHP_URL_QUERY);
    }
}
