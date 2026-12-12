<?php

namespace Tests\Feature\Auth;

use App\Models\User;
use Illuminate\Database\Migrations\Migration;
use Illuminate\Foundation\Testing\RefreshDatabase;
use Illuminate\Routing\Route as RoutingRoute;
use Illuminate\Support\Facades\DB;
use Illuminate\Support\Facades\Route;
use Illuminate\Support\Facades\Schema;
use PHPUnit\Framework\Attributes\DataProvider;
use SplFileInfo;
use Symfony\Component\Finder\Finder;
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

    public function test_no_client_code_or_user_text_mentions_passkeys(): void
    {
        // The route helpers in resources/js/{actions,routes,wayfinder} are
        // generated from the PHP routes and are not in git.
        $files = Finder::create()->files()
            ->in([resource_path('js'), resource_path('views')])
            ->exclude(['actions', 'routes', 'wayfinder']);

        $matches = collect([...iterator_to_array($files), new SplFileInfo(base_path('package.json'))])
            ->filter(fn (SplFileInfo $file): bool => stripos((string) file_get_contents($file->getPathname()), 'passkey') !== false)
            ->map(fn (SplFileInfo $file): string => str_replace(base_path().'/', '', $file->getPathname()))
            ->values()
            ->all();

        $this->assertSame([], $matches);
    }

    public function test_the_migrations_drop_the_passkeys_table(): void
    {
        $this->assertFalse(Schema::hasTable('passkeys'));
    }

    public function test_a_user_with_passkey_rows_can_sign_in_with_a_password_after_the_drop(): void
    {
        $this->migration('2024_01_01_000000_create_passkeys_table.php')->up();
        $user = User::factory()->create();
        DB::table('passkeys')->insert([
            'user_id' => $user->id,
            'name' => 'Laptop',
            'credential_id' => 'credential-1',
            'credential' => '{}',
            'created_at' => now(),
            'updated_at' => now(),
        ]);

        $this->migration('2026_12_11_000800_drop_passkeys_table.php')->up();

        $this->assertFalse(Schema::hasTable('passkeys'));
        $this->post(route('login.store'), ['email' => $user->email, 'password' => 'password'])
            ->assertRedirect(route('dashboard', absolute: false));
        $this->assertAuthenticatedAs($user);
    }

    public function test_the_rollback_creates_the_table_of_the_old_migration_again(): void
    {
        $drop = $this->migration('2026_12_11_000800_drop_passkeys_table.php');

        $drop->down();
        $restored = $this->tableShape('passkeys');
        $drop->up();

        $this->migration('2024_01_01_000000_create_passkeys_table.php')->up();
        $original = $this->tableShape('passkeys');

        $this->assertNotSame([], $original['columns']);
        $this->assertEquals($original, $restored);
    }

    private function migration(string $file): Migration
    {
        return require database_path('migrations/'.$file);
    }

    /**
     * @return array{columns: list<mixed>, indexes: list<mixed>, foreign_keys: list<mixed>}
     */
    private function tableShape(string $table): array
    {
        return [
            'columns' => Schema::getColumns($table),
            'indexes' => collect(Schema::getIndexes($table))->sortBy('name')->values()->all(),
            'foreign_keys' => Schema::getForeignKeys($table),
        ];
    }
}
