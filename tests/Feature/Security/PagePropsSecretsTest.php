<?php

namespace Tests\Feature\Security;

use App\Models\Issue;
use App\Models\NotificationChannel;
use App\Models\Organization;
use App\Models\OrganizationInvitation;
use App\Models\Project;
use App\Models\ProjectKey;
use App\Models\User;
use Illuminate\Foundation\Testing\RefreshDatabase;
use Illuminate\Routing\Route as RoutingRoute;
use Illuminate\Support\Facades\File;
use Illuminate\Support\Facades\Route;
use Illuminate\Testing\TestResponse;
use Illuminate\View\View;
use Inertia\Support\SessionKey;
use Inertia\Testing\AssertableInertia as Assert;
use Symfony\Component\Finder\SplFileInfo;
use Tests\TestCase;

/**
 * No page prop holds a secret. The test walks each GET route of the web
 * group, so a new page is scanned with no edit here. For each page that
 * renders, it scans the props and the deferred props for a banned key name
 * and for the stored value of each secret.
 *
 * Key names match exactly, so `client_token` and `access_token_masked` pass.
 * ALLOWED_KEYS lists each banned key that a page holds on purpose.
 */
class PagePropsSecretsTest extends TestCase
{
    use RefreshDatabase;

    private const BANNED_KEYS = ['token', 'secret', 'password', 'two_factor_secret', 'two_factor_recovery_codes', 'remember_token'];

    /**
     * Component => dotted prop paths. A `*` matches one segment.
     */
    private const ALLOWED_KEYS = [
        // The visitor holds the reset link, and the form posts the token back.
        'auth/ResetPassword' => ['token'],
        // The edit form gets {value: null, set: bool}, never the stored secret.
        // fields.*.*.secret is a boolean that says the form field holds a secret.
        'channels/Index' => ['channels.*.editable.secret', 'fields.*.*.secret'],
    ];

    private const AUTHENTICATED_PAGES = [
        'auth/ConfirmPassword', 'auth/AcceptInvitation', 'projects/Index', 'members/Index', 'channels/Index',
        'projects/FirstEvent', 'issues/Index', 'issues/Show', 'releases/Index', 'alerts/Index', 'projects/Keys',
        'projects/Settings', 'settings/Profile', 'settings/Security', 'settings/Appearance',
    ];

    /**
     * Viewer => each component that the walk renders. A new page must be added here.
     */
    private const RENDERED = [
        'guest' => ['auth/Login', 'auth/ForgotPassword', 'auth/ResetPassword', 'auth/AcceptInvitation'],
        Organization::ROLE_OWNER => [...self::AUTHENTICATED_PAGES, 'projects/Create'],
        Organization::ROLE_ADMIN => [...self::AUTHENTICATED_PAGES, 'projects/Create'],
        Organization::ROLE_MEMBER => self::AUTHENTICATED_PAGES,
    ];

    /**
     * The pages that no GET of the walk reaches, with the reason.
     */
    private const NEVER_RENDERED = [
        'auth/TwoFactorChallenge' => 'Fortify shows it only after a password login of a 2FA user, not on a plain GET.',
        'auth/Setup' => 'It shows only on a new instance with no user, and the test has users.',
        'auth/VerifyEmail' => 'It shows only to a user with no verified email, and the test users are verified.',
    ];

    private const INVITATION_TOKEN = 'invitation-token-9f8e7d6c5b4a39281706f5e4d3c2b1a0';

    private Organization $organization;

    private Project $project;

    private Issue $issue;

    /** @var array<string, User> */
    private array $users = [];

    /** @var list<string> */
    private array $secrets = [];

    protected function setUp(): void
    {
        parent::setUp();

        $this->organization = Organization::factory()->create(['name' => 'Acme']);
        $this->project = Project::factory()->for($this->organization)->create(['name' => 'Checkout']);
        $this->issue = Issue::factory()->for($this->project)->create();

        foreach ([Organization::ROLE_OWNER, Organization::ROLE_ADMIN, Organization::ROLE_MEMBER] as $role) {
            $user = User::factory()->withTwoFactor()->create([
                'email' => "{$role}@example.com",
                'remember_token' => "remember-{$role}-0123456789abcdef0123456789abcdef",
                'two_factor_secret' => encrypt("TOTPSECRET{$role}ABCDEFGHIJKLMNOP"),
                'two_factor_recovery_codes' => encrypt(json_encode(["recovery-{$role}-0001"])),
            ]);
            $this->organization->users()->attach($user, ['role' => $role]);
            $this->users[$role] = $user;

            $plain = $user->createToken('agent', ['*'])->plainTextToken;
            array_push(
                $this->secrets,
                (string) $user->password,
                (string) $user->remember_token,
                (string) $user->getRawOriginal('two_factor_secret'),
                "TOTPSECRET{$role}ABCDEFGHIJKLMNOP",
                (string) $user->getRawOriginal('two_factor_recovery_codes'),
                "recovery-{$role}-0001",
                explode('|', $plain, 2)[1],
                (string) $user->tokens()->value('token'),
            );
        }

        $this->project->keys()->create(['name' => 'Default', 'kind' => ProjectKey::KIND_SENTRY, 'public_key' => ProjectKey::newPublicKey()]);
        $this->project->keys()->create(['name' => 'Browser', 'kind' => ProjectKey::KIND_ROLLBAR, 'public_key' => ProjectKey::newPublicKey(), 'scope' => ProjectKey::SCOPE_POST_CLIENT_ITEM]);
        $this->secrets[] = $this->project->keys()->create(['name' => 'Server', 'kind' => ProjectKey::KIND_ROLLBAR, 'public_key' => ProjectKey::newPublicKey(), 'scope' => ProjectKey::SCOPE_POST_SERVER_ITEM])->public_key;

        NotificationChannel::factory()->for($this->organization)->create(['name' => 'Hook', 'type' => 'webhook', 'config' => ['url' => 'https://hooks.example.com/a?token=hook-token-789', 'secret' => 'whsec_signing-secret-000']]);
        array_push($this->secrets, 'hook-token-789', 'whsec_signing-secret-000');

        OrganizationInvitation::factory()->for($this->organization)->withToken(self::INVITATION_TOKEN)->create(['email' => 'invited@example.com']);
        $this->secrets[] = self::INVITATION_TOKEN;
    }

    public function test_no_page_prop_holds_a_secret_for_each_role(): void
    {
        foreach (['guest', Organization::ROLE_OWNER, Organization::ROLE_ADMIN, Organization::ROLE_MEMBER] as $viewer) {
            $components = $this->walk($viewer, function (string $component, string $path, mixed $key, mixed $value) use ($viewer): void {
                if (is_string($key) && in_array(strtolower($key), self::BANNED_KEYS, true)) {
                    $this->fail("{$viewer}: {$component} has the banned prop key [{$path}].");
                }

                if (is_string($value)) {
                    foreach ($this->secrets as $secret) {
                        $this->assertStringNotContainsString($secret, $value, "{$viewer}: {$component} holds a secret in [{$path}].");
                    }
                }
            });

            $this->assertEqualsCanonicalizing(self::RENDERED[$viewer], $components, "{$viewer}: the walk lost a page or found a new one. Update RENDERED.");
        }

        // A .vue page and its .tsx port count as one page.
        $pages = array_values(array_unique(array_map(
            fn (SplFileInfo $file): string => str_replace('\\', '/', substr($file->getRelativePathname(), 0, -strlen($file->getExtension()) - 1)),
            File::allFiles(resource_path('js/pages')),
        )));
        $known = array_values(array_unique([...array_merge(...array_values(self::RENDERED)), ...array_keys(self::NEVER_RENDERED)]));
        $this->assertEqualsCanonicalizing($pages, $known, 'Each page is in RENDERED or in NEVER_RENDERED.');
    }

    /**
     * A server token reaches a page one time, in the flash of the create or
     * rotate action. The next GET of the Keys page holds a masked value.
     */
    public function test_a_new_or_rotated_server_token_shows_one_time(): void
    {
        $admin = $this->users[Organization::ROLE_ADMIN];
        $keys = "/projects/{$this->project->id}/keys";
        $server = $this->project->keys()->where('scope', ProjectKey::SCOPE_POST_SERVER_ITEM)->sole();

        $rotated = $this->actingAs($admin)->from($keys)->post("{$keys}/{$server->id}/rotate")->assertRedirect($keys);
        $token = (string) $server->fresh()?->public_key;
        $rotated->assertInertiaFlash('server_token', ['id' => $server->id, 'name' => 'Server', 'value' => $token]);

        $this->actingAs($admin)->get($keys)->assertInertia(fn (Assert $page) => $page->hasFlash('server_token.value', $token));
        $next = $this->actingAs($admin)->get($keys)->assertInertia(fn (Assert $page) => $page->missingFlash('server_token'));
        $this->assertStringNotContainsString($token, (string) $next->getContent());

        // A DSN key and a browser token are public, and show on the page.
        $this->actingAs($admin)->from($keys)->post($keys, ['name' => 'Browser 2', 'kind' => 'rollbar', 'scope' => ProjectKey::SCOPE_POST_CLIENT_ITEM])
            ->assertInertiaFlashMissing('server_token');
        $sentry = $this->project->keys()->where('kind', ProjectKey::KIND_SENTRY)->sole();
        $this->actingAs($admin)->from($keys)->post("{$keys}/{$sentry->id}/rotate")->assertInertiaFlashMissing('server_token');

        $this->actingAs($admin)->from($keys)->post($keys, ['name' => 'Worker', 'kind' => 'rollbar', 'scope' => ProjectKey::SCOPE_POST_SERVER_ITEM])
            ->assertInertiaFlash('server_token.value', $this->project->keys()->where('name', 'Worker')->value('public_key'));
    }

    /**
     * An owner or an admin reads an existing server token with no rotate.
     * The action needs a recent password confirmation, and the value shows
     * one time, in the same flash as a rotate.
     */
    public function test_an_admin_reveals_the_server_token_one_time_after_a_password_confirmation(): void
    {
        $keys = "/projects/{$this->project->id}/keys";
        $server = $this->project->keys()->where('scope', ProjectKey::SCOPE_POST_SERVER_ITEM)->sole();
        $reveal = "{$keys}/{$server->id}/reveal";
        $confirmed = ['auth.password_confirmed_at' => time()];

        // The session keeps the confirmation, so this case runs first.
        $admin = $this->users[Organization::ROLE_ADMIN];
        $this->actingAs($admin)->from($keys)->post($reveal)
            ->assertRedirect('/user/confirm-password')
            ->assertSessionHas('url.intended', url($keys))
            ->assertInertiaFlashMissing('server_token');
        $this->actingAs($admin)->get($keys)->assertInertia(fn (Assert $page) => $page->missingFlash('server_token'));

        $this->actingAs($this->users[Organization::ROLE_MEMBER])->withSession($confirmed)->from($keys)->post($reveal)->assertForbidden();

        $this->actingAs($admin)->withSession($confirmed)->from($keys)->post($reveal)
            ->assertRedirect($keys)
            ->assertInertiaFlash('server_token', ['id' => $server->id, 'name' => 'Server', 'value' => $server->public_key]);
        $this->assertSame($server->public_key, $server->fresh()?->public_key, 'A reveal does not rotate the key.');

        $this->actingAs($admin)->get($keys)->assertInertia(fn (Assert $page) => $page->hasFlash('server_token.value', $server->public_key));
        $next = $this->actingAs($admin)->get($keys)->assertInertia(fn (Assert $page) => $page->missingFlash('server_token'));
        $this->assertStringNotContainsString($server->public_key, (string) $next->getContent());

        // A DSN key is public, so it has nothing to reveal.
        $sentry = $this->project->keys()->where('kind', ProjectKey::KIND_SENTRY)->sole();
        $this->actingAs($admin)->withSession($confirmed)->post("{$keys}/{$sentry->id}/reveal")->assertNotFound();
    }

    /**
     * An invitation link reaches a page one time, in the flash of the invite,
     * and only for the admin who made it. The accept page posts to its own
     * URL, so its props hold no token.
     */
    public function test_an_invitation_link_shows_one_time_to_its_maker(): void
    {
        $admin = $this->users[Organization::ROLE_ADMIN];

        $this->actingAs($admin)->from('/members')->post('/members/invitations', ['email' => 'new@example.com', 'role' => 'member'])
            ->assertInertiaFlash('invitation.email', 'new@example.com');
        $url = (string) session(SessionKey::FLASH_DATA)['invitation']['url'];
        $token = basename((string) parse_url($url, PHP_URL_PATH));

        $this->actingAs($admin)->get('/members')->assertInertia(fn (Assert $page) => $page->hasFlash('invitation.url', $url));
        $next = $this->actingAs($admin)->get('/members')->assertInertia(fn (Assert $page) => $page->missingFlash('invitation'));
        $this->assertStringNotContainsString($token, (string) $next->getContent());

        $member = $this->actingAs($this->users[Organization::ROLE_MEMBER])->get('/members')
            ->assertInertia(fn (Assert $page) => $page->where('invitations', [])->missingFlash('invitation'));
        $this->assertStringNotContainsString($token, (string) $member->getContent());

        $this->app['auth']->forgetGuards();
        $this->post('/logout');
        $this->get($url)->assertInertia(fn (Assert $page) => $page
            ->component('auth/AcceptInvitation')
            ->missing('token')
            ->where('invitation.email', 'new@example.com'));
    }

    public function test_the_shared_user_has_four_fields(): void
    {
        $user = $this->users[Organization::ROLE_MEMBER];

        $this->actingAs($user)->get('/settings/profile')->assertInertia(fn (Assert $page) => $page
            ->where('auth.user', [
                'id' => $user->id,
                'name' => $user->name,
                'email' => 'member@example.com',
                'two_factor_enabled' => true,
            ]));
    }

    /**
     * A member sees the names of the other members, never an email. Only the
     * own email of the member is in the shared user.
     */
    public function test_a_member_sees_no_other_email_on_any_page(): void
    {
        $emails = ['owner@example.com', 'admin@example.com', 'invited@example.com'];

        $this->walk(Organization::ROLE_MEMBER, function (string $component, string $path, mixed $key, mixed $value) use ($emails): void {
            // The holder of an invitation link sees the invited email.
            if (is_string($value) && $component !== 'auth/AcceptInvitation') {
                foreach ($emails as $email) {
                    $this->assertStringNotContainsString($email, $value, "member: {$component} shows an email in [{$path}].");
                }
            }
        });
    }

    public function test_no_user_text_says_passkey(): void
    {
        $roots = array_filter([lang_path(), resource_path('views'), resource_path('js')], fn (string $path): bool => is_dir($path));
        $generated = [resource_path('js/actions'), resource_path('js/routes'), resource_path('js/wayfinder')];

        foreach ($roots as $root) {
            foreach (File::allFiles($root) as $file) {
                if (array_filter($generated, fn (string $path): bool => str_starts_with($file->getPathname(), $path)) !== []) {
                    continue;
                }

                $this->assertStringNotContainsStringIgnoringCase('passkey', $file->getContents(), $file->getPathname());
            }
        }
    }

    /**
     * Visits each GET route of the web group as the viewer and calls the
     * visitor for each prop of each rendered page. Returns the components.
     *
     * @param  callable(string, string, mixed, mixed): void  $visit
     * @return list<string>
     */
    private function walk(string $viewer, callable $visit): array
    {
        $components = [];

        foreach (Route::getRoutes()->getRoutes() as $route) {
            if (! in_array('GET', $route->methods(), true) || ! in_array('web', $route->gatherMiddleware(), true)) {
                continue;
            }

            $this->app['auth']->forgetGuards();
            $request = $viewer === 'guest' ? $this : $this->actingAs($this->users[$viewer]);
            $url = $this->url($route);
            $response = $request->withSession(['auth.password_confirmed_at' => time()])->get($url);
            $this->assertLessThan(500, $response->getStatusCode(), "{$viewer}: GET {$url} failed.");
            $page = $this->page($response);

            if ($page === null) {
                continue;
            }

            $components[] = $page['component'];
            $this->scan($page['component'], $page['props'], '', $visit);

            foreach ($this->deferredProps($page) as $props) {
                $this->scan($page['component'], $props, '', $visit);
            }
        }

        return $components;
    }

    private function url(RoutingRoute $route): string
    {
        $values = [
            'project' => (string) $this->project->id,
            'issue' => (string) $this->issue->id,
            'token' => self::INVITATION_TOKEN,
            'user' => (string) $this->users[Organization::ROLE_OWNER]->id,
            'id' => (string) $this->users[Organization::ROLE_OWNER]->id,
            'nonce' => 'not-a-nonce',
            'hash' => sha1('owner@example.com'),
        ];

        return '/'.ltrim((string) preg_replace_callback('/\{(\w+)\??\}/', function (array $match) use ($route, $values): string {
            $this->assertArrayHasKey($match[1], $values, "Give the route parameter {{$match[1]}} of [{$route->uri()}] a value in PagePropsSecretsTest::url().");

            return $values[$match[1]];
        }, $route->uri()), '/');
    }

    /**
     * @return array{component: string, props: array<string, mixed>, url: string, version: string|null, deferredProps?: array<string, list<string>>}|null
     */
    private function page(TestResponse $response): ?array
    {
        $original = $response->baseResponse->getOriginalContent();

        if (! $original instanceof View || ! isset($original->getData()['page'])) {
            return null;
        }

        return $original->getData()['page'];
    }

    /**
     * Loads each group of deferred props with a partial reload.
     *
     * @param  array{component: string, url: string, version: string|null, deferredProps?: array<string, list<string>>}  $page
     * @return list<array<string, mixed>>
     */
    private function deferredProps(array $page): array
    {
        $loaded = [];

        foreach ($page['deferredProps'] ?? [] as $names) {
            // Headers for this request only. withHeaders() would keep them for the next routes.
            $loaded[] = $this->get($page['url'], [
                'X-Inertia' => 'true',
                'X-Inertia-Version' => (string) $page['version'],
                'X-Inertia-Partial-Component' => $page['component'],
                'X-Inertia-Partial-Data' => implode(',', $names),
            ])->assertOk()->json('props');
        }

        return $loaded;
    }

    /**
     * @param  array<array-key, mixed>  $props
     * @param  callable(string, string, mixed, mixed): void  $visit
     */
    private function scan(string $component, array $props, string $prefix, callable $visit): void
    {
        foreach ($props as $key => $value) {
            $path = ltrim($prefix.'.'.(is_int($key) ? '*' : $key), '.');

            // An allowed node skips its own check. Its children are still scanned.
            if (! $this->allowed($component, $path)) {
                $visit($component, $path, $key, $value);
            }

            if (is_array($value)) {
                $this->scan($component, $value, $path, $visit);
            }
        }
    }

    private function allowed(string $component, string $path): bool
    {
        foreach (self::ALLOWED_KEYS[$component] ?? [] as $pattern) {
            if (preg_match('/^'.str_replace('\*', '[^.]+', preg_quote($pattern, '/')).'$/', $path) === 1) {
                return true;
            }
        }

        return false;
    }
}
