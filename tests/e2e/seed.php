<?php

/**
 * Seeds the database of the e2e smoke. playwright.config.ts runs this file
 * before it starts the server. It deletes every table, runs
 * `rustybar:demo`, adds the records that the demo does not have, and writes
 * tests/e2e/.state/fixtures.json for tests/e2e/fixtures.ts.
 *
 * It refuses to run without RUSTYBAR_E2E=1, so it cannot delete a
 * development database by accident.
 */

use App\Models\Event;
use App\Models\Issue;
use App\Models\Organization;
use App\Models\Project;
use App\Models\User;
use App\Support\Instance\LoginLink;
use Carbon\CarbonImmutable;
use Illuminate\Contracts\Console\Kernel;
use Illuminate\Support\Facades\Artisan;
use Illuminate\Support\Facades\DB;
use Illuminate\Support\Facades\Password;
use Illuminate\Support\Str;

require __DIR__.'/../../vendor/autoload.php';

if (getenv('RUSTYBAR_E2E') !== '1') {
    fwrite(STDERR, "Set RUSTYBAR_E2E=1 to seed the e2e database. This script deletes every table.\n");
    exit(1);
}

$state = __DIR__.'/.state';

if (! is_dir($state)) {
    mkdir($state, 0755, true);
}

$app = require __DIR__.'/../../bootstrap/app.php';
$app->make(Kernel::class)->bootstrap();

// A cached config or a DB_URL in .env can win over the DB_* values that
// playwright.config.ts sets. Check the database that Laravel really uses.
$database = basename((string) DB::connection()->getDatabaseName());

if (! str_contains($database, 'e2e')) {
    fwrite(STDERR, "The e2e seed stopped: the database \"{$database}\" is not an e2e database. Its name must contain \"e2e\". Run `php artisan config:clear` and remove DB_URL from .env.\n");
    exit(1);
}

// migrate:fresh needs the SQLite file to exist.
if (DB::connection()->getDriverName() === 'sqlite') {
    touch((string) DB::connection()->getDatabaseName());
}

const E2E_PASSWORD = 'e2e-password-example';

// Well-known base32 example secrets, one for each two-factor user. The two-factor
// tests make their codes from them. Fortify refuses a code that was used in the last
// window for any user, so the users need different secrets.
const E2E_TWO_FACTOR_SECRETS = ['JBSWY3DPEHPK3PXP', 'GEZDGNBVGY3TQOJQ'];

Artisan::call('migrate:fresh', ['--force' => true]);
Artisan::call('rustybar:demo', ['--email' => 'ana@example.com', '--password' => E2E_PASSWORD]);

$now = CarbonImmutable::now('UTC');
$owner = User::query()->where('email', 'ana@example.com')->firstOrFail();
$organization = Organization::query()->where('slug', 'example-demo')->firstOrFail();
$storefront = Project::query()->where('organization_id', $organization->id)->where('name', 'Storefront')->firstOrFail();

// The demo member has a random password. The smoke logs in with a known one.
$member = User::query()->where('email', 'cleo@example.com')->firstOrFail();
$member->forceFill(['password' => E2E_PASSWORD])->save();

// A user whose organization has no project: the empty state of Projects.
$noProjects = User::query()->create(['name' => 'Noa Example', 'email' => 'noa@example.com', 'password' => E2E_PASSWORD]);
$noProjects->forceFill(['email_verified_at' => $now])->save();
$emptyOrganization = Organization::query()->create(['name' => 'Empty Example', 'slug' => 'example-empty']);
$emptyOrganization->users()->attach($noProjects->id, ['role' => Organization::ROLE_OWNER]);

// Users with two-factor authentication on. A login uses up the code of the current
// window, so a test retry takes the second user. The second user is in the empty
// organization, so the member lists of Example Inc do not change.
$twoFactorUsers = [];

foreach ([['Tia Example', 'tia@example.com', $organization], ['Tom Example', 'tom@example.com', $emptyOrganization]] as $index => [$name, $email, $team]) {
    $user = User::query()->create(['name' => $name, 'email' => $email, 'password' => E2E_PASSWORD]);
    $user->forceFill([
        'email_verified_at' => $now,
        'two_factor_secret' => encrypt(E2E_TWO_FACTOR_SECRETS[$index]),
        'two_factor_recovery_codes' => encrypt(json_encode(['e2e-recovery-code-1', 'e2e-recovery-code-2'], JSON_THROW_ON_ERROR)),
        'two_factor_confirmed_at' => $now,
    ])->save();
    $team->users()->attach($user->id, ['role' => Organization::ROLE_MEMBER]);
    $twoFactorUsers[] = $user;
}

// Users with a password reset token: the status message of the login page.
// A reset uses up the token, so a test retry takes the second user.
$resets = [];

foreach (['Rae Example' => 'rae@example.com', 'Ray Example' => 'ray@example.com'] as $name => $email) {
    $user = User::query()->create(['name' => $name, 'email' => $email, 'password' => E2E_PASSWORD]);
    $user->forceFill(['email_verified_at' => $now])->save();
    $resets[] = ['email' => $user->email, 'name' => $user->name, 'token' => Password::broker()->createToken($user)];
}

// A user who did not verify the email address: the verify email page.
$unverified = User::query()->create(['name' => 'Uma Example', 'email' => 'uma@example.com', 'password' => E2E_PASSWORD]);

/**
 * Makes an issue with one event in the Storefront project.
 *
 * @param  array<string, mixed>  $payload
 */
$issueWithEvent = function (string $title, array $payload) use ($storefront, $now): int {
    $eventId = (string) Str::uuid();
    $payload += [
        'event_id' => $eventId,
        'timestamp' => $now->format('Y-m-d\TH:i:s.u\Z'),
        'platform' => 'php',
        'level' => 'error',
        'environment' => 'production',
        'release' => '2026.12.1',
    ];

    $issue = new Issue;
    $issue->forceFill([
        'project_id' => $storefront->id,
        'fingerprint' => hash('sha256', $storefront->id.'|'.$title),
        'grouping_version' => 1,
        'title' => $title,
        'culprit' => 'e2e',
        'level' => 'error',
        'platform' => 'php',
        'status' => 'unresolved',
        'first_seen' => $now,
        'last_seen' => $now,
        'times_seen' => 1,
        'users_seen' => 0,
        'first_release' => '2026.12.1',
        'last_release' => '2026.12.1',
    ])->save();

    $event = new Event;
    $event->forceFill([
        'project_id' => $storefront->id,
        'issue_id' => $issue->id,
        'event_id' => $eventId,
        'received_at' => $now,
        'occurred_at' => $now,
        'environment' => 'production',
        'release' => '2026.12.1',
        'level' => 'error',
        'platform' => 'php',
        'payload' => $payload,
    ])->save();

    return $issue->id;
};

$javascriptUrl = $issueWithEvent('LinkError: event with a javascript URL', [
    'message' => ['formatted' => 'LinkError: event with a javascript URL'],
    'request' => ['url' => 'javascript:alert(1)', 'method' => 'GET', 'headers' => ['Referer' => 'javascript:alert(2)']],
]);

$frames = [];

for ($n = 1; $n <= 12; $n++) {
    $frames[] = ['filename' => "vendor/example/framework/src/Layer{$n}.php", 'function' => "handle{$n}", 'lineno' => 10 + $n, 'in_app' => false];
}

$frames[] = ['filename' => 'app/Http/Controllers/CheckoutController.php', 'function' => 'store', 'lineno' => 42, 'in_app' => true];

$systemFrames = $issueWithEvent('RuntimeException: trace with 12 system frames', [
    'exception' => ['values' => [['type' => 'RuntimeException', 'value' => 'trace with 12 system frames', 'stacktrace' => ['frames' => $frames]]]],
]);

// The demo has 4 releases per project. 22 more releases with no events give
// the releases page of "Checkout web" a second page (25 rows per page).
$checkout = Project::query()->where('organization_id', $organization->id)->where('name', 'Checkout web')->firstOrFail();

for ($n = 2; $n <= 23; $n++) {
    $checkout->releases()->create(['version' => "2026.12.{$n}"])->forceFill(['created_at' => $now->subHours(24 - $n)])->save();
}

$muted = Issue::query()->where('project_id', $storefront->id)->where('status', 'muted')->orderBy('id')->firstOrFail();

/**
 * A one-time login link as a path and a query. The e2e server can run on a
 * different host than APP_URL of this script.
 */
function e2eLoginLink(User $user): string
{
    $url = LoginLink::create($user, 120);

    return parse_url($url, PHP_URL_PATH).'?'.parse_url($url, PHP_URL_QUERY);
}

$fixtures = [
    'password' => E2E_PASSWORD,
    'users' => [
        'owner' => ['email' => $owner->email, 'name' => $owner->name],
        'member' => ['email' => $member->email, 'name' => $member->name],
        'twoFactor' => array_map(fn (User $user, string $secret): array => [
            'email' => $user->email,
            'name' => $user->name,
            'secret' => $secret,
            'loginLink' => e2eLoginLink($user),
        ], $twoFactorUsers, E2E_TWO_FACTOR_SECRETS),
        'noProjects' => ['email' => $noProjects->email, 'name' => $noProjects->name],
        'resets' => $resets,
        'unverified' => ['email' => $unverified->email, 'name' => $unverified->name],
    ],
    'projects' => Project::query()->where('organization_id', $organization->id)->orderBy('name')->get(['id', 'name'])
        ->map(fn (Project $project): array => ['id' => $project->id, 'name' => $project->name])->all(),
    'issues' => [
        'muted' => $muted->id,
        'javascriptUrl' => $javascriptUrl,
        'systemFrames' => $systemFrames,
    ],
];

file_put_contents($state.'/fixtures.json', json_encode($fixtures, JSON_PRETTY_PRINT | JSON_THROW_ON_ERROR)."\n");
fwrite(STDOUT, "Seeded the e2e database.\n");
