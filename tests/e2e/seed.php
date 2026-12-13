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

use App\Models\Organization;
use App\Models\Project;
use App\Models\User;
use Carbon\CarbonImmutable;
use Illuminate\Contracts\Console\Kernel;
use Illuminate\Support\Facades\Artisan;

require __DIR__.'/../../vendor/autoload.php';

if (getenv('RUSTYBAR_E2E') !== '1') {
    fwrite(STDERR, "Set RUSTYBAR_E2E=1 to seed the e2e database. This script deletes every table.\n");
    exit(1);
}

$state = __DIR__.'/.state';

if (! is_dir($state)) {
    mkdir($state, 0755, true);
}

if (getenv('DB_CONNECTION') === 'sqlite') {
    touch((string) getenv('DB_DATABASE'));
}

$app = require __DIR__.'/../../bootstrap/app.php';
$app->make(Kernel::class)->bootstrap();

const E2E_PASSWORD = 'e2e-password-example';

Artisan::call('migrate:fresh', ['--force' => true]);
Artisan::call('rustybar:demo', ['--email' => 'ana@example.com', '--password' => E2E_PASSWORD]);

$now = CarbonImmutable::now('UTC');
$owner = User::query()->where('email', 'ana@example.com')->firstOrFail();
$organization = Organization::query()->where('slug', 'example-demo')->firstOrFail();

// A user whose organization has no project: the empty state of Projects.
$noProjects = User::query()->create(['name' => 'Noa Example', 'email' => 'noa@example.com', 'password' => E2E_PASSWORD]);
$noProjects->forceFill(['email_verified_at' => $now])->save();
Organization::query()->create(['name' => 'Empty Example', 'slug' => 'example-empty'])
    ->users()->attach($noProjects->id, ['role' => Organization::ROLE_OWNER]);

$fixtures = [
    'password' => E2E_PASSWORD,
    'users' => [
        'owner' => ['email' => $owner->email, 'name' => $owner->name],
        'noProjects' => ['email' => $noProjects->email, 'name' => $noProjects->name],
    ],
    'projects' => Project::query()->where('organization_id', $organization->id)->orderBy('name')->get(['id', 'name'])
        ->map(fn (Project $project): array => ['id' => $project->id, 'name' => $project->name])->all(),
];

file_put_contents($state.'/fixtures.json', json_encode($fixtures, JSON_PRETTY_PRINT | JSON_THROW_ON_ERROR)."\n");
fwrite(STDOUT, "Seeded the e2e database.\n");
