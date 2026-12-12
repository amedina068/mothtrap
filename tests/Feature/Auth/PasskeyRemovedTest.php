<?php

namespace Tests\Feature\Auth;

use App\Models\User;
use Illuminate\Foundation\Testing\RefreshDatabase;
use Illuminate\Routing\Route as RoutingRoute;
use Illuminate\Support\Facades\Route;
use PHPUnit\Framework\Attributes\DataProvider;
use Tests\TestCase;

/**
 * rustybar has no passkey sign-in. Two-factor authentication with TOTP stays.
 */
class PasskeyRemovedTest extends TestCase
{
    use RefreshDatabase;

    /**
     * @return array<string, array{0: string, 1: string}>
     */
    public static function passkeyRoutes(): array
    {
        return [
            'well-known endpoints' => ['get', '/.well-known/passkey-endpoints'],
            'login options' => ['get', '/passkeys/login/options'],
            'login' => ['post', '/passkeys/login'],
            'confirm options' => ['get', '/passkeys/confirm/options'],
            'confirm' => ['post', '/passkeys/confirm'],
            'registration options' => ['get', '/user/passkeys/options'],
            'register' => ['post', '/user/passkeys'],
            'remove' => ['delete', '/user/passkeys/1'],
        ];
    }

    #[DataProvider('passkeyRoutes')]
    public function test_the_passkey_route_is_not_found_for_a_guest(string $method, string $uri): void
    {
        $this->json($method, $uri)->assertNotFound();
    }

    #[DataProvider('passkeyRoutes')]
    public function test_the_passkey_route_is_not_found_for_a_signed_in_user(string $method, string $uri): void
    {
        $this->actingAs(User::factory()->create())
            ->withSession(['auth.password_confirmed_at' => time()])
            ->json($method, $uri)
            ->assertNotFound();
    }

    public function test_no_route_name_or_uri_mentions_passkeys(): void
    {
        $routes = collect(Route::getRoutes()->getRoutes())
            ->filter(fn (RoutingRoute $route): bool => str_contains(strtolower($route->uri().' '.$route->getName()), 'passkey'))
            ->map(fn (RoutingRoute $route): string => $route->uri())
            ->values()
            ->all();

        $this->assertSame([], $routes);
    }

    public function test_the_two_factor_routes_stay(): void
    {
        foreach ([
            'two-factor.login', 'two-factor.login.store', 'two-factor.enable', 'two-factor.confirm',
            'two-factor.disable', 'two-factor.qr-code', 'two-factor.secret-key',
            'two-factor.recovery-codes', 'two-factor.regenerate-recovery-codes',
            'password.confirm', 'password.confirm.store',
        ] as $name) {
            $this->assertTrue(Route::has($name), "The route {$name} is missing.");
        }
    }

    public function test_the_user_model_has_no_passkey_relation(): void
    {
        $this->assertFalse(method_exists(User::class, 'passkeys'));
    }
}
