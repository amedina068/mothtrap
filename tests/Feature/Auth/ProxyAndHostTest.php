<?php

namespace Tests\Feature\Auth;

use App\Actions\Organizations\InviteMember;
use App\Models\Organization;
use App\Models\User;
use Illuminate\Auth\Notifications\ResetPassword;
use Illuminate\Foundation\Testing\RefreshDatabase;
use Illuminate\Support\Facades\Notification;
use Illuminate\Support\Facades\Route;
use Tests\TestCase;

/**
 * The bundled Caddy sends each request from 127.0.0.1 with X-Forwarded-For.
 * The app trusts that proxy, so the IP-keyed limits see the client. A
 * forged Host header never reaches a link in an email.
 */
class ProxyAndHostTest extends TestCase
{
    use RefreshDatabase;

    /**
     * Post a wrong password and return the error on the email field.
     */
    private function failLogin(string $email, string $remoteAddress, string $forwardedFor): string
    {
        return (string) $this->withServerVariables(['REMOTE_ADDR' => $remoteAddress])
            ->withHeader('X-Forwarded-For', $forwardedFor)
            ->postJson('/login', ['email' => $email, 'password' => 'wrong-password'])
            ->assertUnprocessable()
            ->json('errors.email.0');
    }

    private function assertLockedOut(string $emailError): void
    {
        $this->assertStringStartsWith('Too many login attempts.', $emailError);
    }

    private function assertNotLockedOut(string $emailError): void
    {
        $this->assertSame('These credentials do not match our records.', $emailError);
    }

    public function test_the_login_limit_of_one_client_behind_the_proxy_does_not_lock_out_another_client(): void
    {
        $user = User::factory()->create();

        for ($i = 0; $i < 5; $i++) {
            $this->failLogin($user->email, '127.0.0.1', '203.0.113.10');
        }

        $this->assertLockedOut($this->failLogin($user->email, '127.0.0.1', '203.0.113.10'));
        $this->assertNotLockedOut($this->failLogin($user->email, '127.0.0.1', '198.51.100.20'));
    }

    public function test_x_forwarded_for_from_an_untrusted_address_is_ignored(): void
    {
        $user = User::factory()->create();

        for ($i = 0; $i < 5; $i++) {
            $this->failLogin($user->email, '198.51.100.7', "203.0.113.{$i}");
        }

        // A new forged value does not give the attacker a new limit.
        $this->assertLockedOut($this->failLogin($user->email, '198.51.100.7', '203.0.113.99'));
    }

    public function test_trusted_proxies_comes_from_the_environment(): void
    {
        config(['rustybar.trusted_proxies' => ['172.16.0.0/12']]);
        Route::get('/_test/ip', fn () => request()->ip())->middleware('web');

        $this->withServerVariables(['REMOTE_ADDR' => '172.18.0.1'])
            ->withHeader('X-Forwarded-For', '203.0.113.10')
            ->get('/_test/ip')
            ->assertSee('203.0.113.10');
    }

    public function test_a_forged_host_is_refused(): void
    {
        Notification::fake();
        $user = User::factory()->create();

        $response = $this->post('http://evil.example.com/forgot-password', ['email' => $user->email]);

        $response->assertBadRequest();
        Notification::assertNothingSent();
    }

    public function test_the_page_for_an_unknown_host_tells_the_user_what_to_set(): void
    {
        // A user opens the app with the IP address of the server, and
        // APP_DOMAIN is not set. Production shows the error page, not the
        // debug page.
        config(['app.debug' => false]);

        $response = $this->get('http://192.168.1.50:48500/setup');

        $response->assertBadRequest();
        $response->assertSee('192.168.1.50');
        $response->assertSee('APP_DOMAIN');
        $response->assertSee('APP_URL=http://192.168.1.50:48500');
        $response->assertSee('TRUSTED_HOSTS=192.168.1.50');
        $response->assertSee('http://localhost:8080');
    }

    public function test_another_bad_request_does_not_show_the_host_help(): void
    {
        config(['app.debug' => false]);
        Route::get('/_test/bad', fn () => abort(400))->middleware('web');

        $this->get('/_test/bad')
            ->assertBadRequest()
            ->assertDontSee('TRUSTED_HOSTS');
    }

    public function test_the_reset_link_uses_app_url_and_not_the_host_of_the_request(): void
    {
        Notification::fake();
        $user = User::factory()->create();

        // 127.0.0.1 is a trusted host (the health check uses it), but the
        // link must still use APP_URL.
        $this->post('http://127.0.0.1:9999/forgot-password', ['email' => $user->email]);

        Notification::assertSentTo($user, ResetPassword::class, function (ResetPassword $notification) use ($user): bool {
            $url = $notification->toMail($user)->actionUrl;

            $this->assertStringStartsWith('http://localhost:8080/reset-password/', $url);

            return true;
        });
    }

    public function test_forwarded_headers_from_the_proxy_do_not_change_the_links(): void
    {
        Route::get('/_test/links', fn () => route('login').' '.app(InviteMember::class)->handle(Organization::factory()->create(), 'new@example.com', Organization::ROLE_MEMBER, null)['url'])->middleware('web');

        $this->withHeader('X-Forwarded-Proto', 'https')
            ->withHeader('X-Forwarded-Port', '8443')
            ->get('http://127.0.0.1/_test/links')
            ->assertSee('http://localhost:8080/login http://localhost:8080/invitations/', false);

        // A forwarded host is checked like the Host header.
        $this->withHeader('X-Forwarded-Host', 'evil.example.com')
            ->get('http://127.0.0.1/_test/links')
            ->assertBadRequest();
    }
}
