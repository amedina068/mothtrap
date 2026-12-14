<?php

namespace Tests\Feature;

use App\Models\User;
use Illuminate\Foundation\Testing\RefreshDatabase;
use Illuminate\Http\Request;
use Inertia\Testing\AssertableInertia;
use Tests\TestCase;

/**
 * Each web page sends the security headers and a CSP with a nonce for each
 * script. The browser test in the PR checks the pages for CSP errors.
 */
class SecurityHeadersTest extends TestCase
{
    use RefreshDatabase;

    public function test_a_web_page_sends_the_security_headers(): void
    {
        User::factory()->create();

        $response = $this->get('/login')->assertOk();

        $response->assertHeader('X-Frame-Options', 'DENY');
        $response->assertHeader('X-Content-Type-Options', 'nosniff');
        $response->assertHeader('Referrer-Policy', 'strict-origin-when-cross-origin');
        $response->assertHeaderMissing('Strict-Transport-Security');

        $csp = (string) $response->headers->get('Content-Security-Policy');
        foreach (["default-src 'self'", "frame-ancestors 'none'", "object-src 'none'", "base-uri 'self'", "form-action 'self'"] as $directive) {
            $this->assertStringContainsString($directive, $csp);
        }
        $this->assertStringNotContainsString('unsafe-eval', $csp);
        $this->assertDoesNotMatchRegularExpression("/script-src[^;]*'unsafe-inline'/", $csp);

        // The inline script of the page has the nonce of the CSP.
        $this->assertMatchesRegularExpression("/script-src 'self' 'nonce-([A-Za-z0-9+\\/=]+)'/", $csp);
        preg_match("/'nonce-([A-Za-z0-9+\\/=]+)'/", $csp, $nonce);
        $this->assertStringContainsString('<script nonce="'.$nonce[1].'">', (string) $response->getContent());
    }

    public function test_each_request_gets_a_new_nonce(): void
    {
        User::factory()->create();

        $first = (string) $this->get('/login')->headers->get('Content-Security-Policy');
        $second = (string) $this->get('/login')->headers->get('Content-Security-Policy');

        $this->assertNotSame($first, $second);
    }

    public function test_the_setup_page_and_an_error_page_send_the_headers(): void
    {
        $this->get('/setup')->assertOk()->assertHeader('X-Frame-Options', 'DENY');

        $user = User::factory()->create();
        $this->get('/register')->assertNotFound()->assertHeader('X-Content-Type-Options', 'nosniff');

        // The route binding answers 404 before the controller runs.
        $this->actingAs($user)->get('/projects/999999/issues')->assertNotFound()->assertHeader('X-Frame-Options', 'DENY');
    }

    public function test_hsts_is_sent_only_over_https(): void
    {
        User::factory()->create();

        $this->get('https://localhost:8080/login')
            ->assertOk()
            ->assertHeader('Strict-Transport-Security', 'max-age=31536000');
    }

    public function test_a_signed_in_page_is_not_kept_in_the_browser_cache(): void
    {
        // Back after log out must not show a page of the signed-in user from
        // the browser cache.
        $user = User::factory()->create();

        $cacheControl = (string) $this->actingAs($user)->get('/settings/profile')->assertOk()->headers->get('Cache-Control');

        $this->assertStringContainsString('no-store', $cacheControl);
        $this->assertStringContainsString('private', $cacheControl);
    }

    public function test_the_history_is_encrypted_when_the_browser_can_decrypt_it(): void
    {
        $user = User::factory()->create();

        $overHttps = AssertableInertia::fromTestResponse($this->actingAs($user)->get('https://localhost:8080/settings/profile'))->toArray();
        $this->assertTrue($overHttps['encryptHistory'] ?? false);

        // A browser treats http://localhost as a secure context.
        $overLocalhost = AssertableInertia::fromTestResponse($this->actingAs($user)->get('http://localhost:8080/settings/profile'))->toArray();
        $this->assertTrue($overLocalhost['encryptHistory'] ?? false);
    }

    public function test_the_history_is_not_encrypted_on_a_plain_http_lan_address(): void
    {
        // A plain HTTP address on the LAN has no crypto.subtle in the browser.
        config(['app.url' => 'http://192.0.2.10:8080']);
        // The trusted host list of an earlier test is static. Clear it, so
        // TrustHosts sets the list for the new APP_URL.
        Request::setTrustedHosts([]);
        $user = User::factory()->create();

        $page = AssertableInertia::fromTestResponse($this->actingAs($user)->get('http://192.0.2.10:8080/settings/profile'))->toArray();

        $this->assertArrayNotHasKey('encryptHistory', $page);
    }
}
