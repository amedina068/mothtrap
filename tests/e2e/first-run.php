<?php

/**
 * The new instance of the first-run journey (tests/e2e/first-run.spec.ts).
 * tests/e2e/servers.ts gives it its own database.
 *
 *   php tests/e2e/first-run.php fresh
 *     Deletes every table and runs the migrations, with no user. Then the
 *     setup page is open. It writes the setup URL to
 *     tests/e2e/.state/first-run.json. playwright.config.ts runs it before
 *     it starts the first-run server.
 *
 *   php tests/e2e/first-run.php event <project id>
 *     Writes the first event of the project with the event factory. The
 *     factory writes the issue, the event and the environment and release
 *     pairs, as the Rust ingest does. The e2e job of CI has no ingest.
 *
 * It refuses to run without RUSTYBAR_E2E=1 or on a database whose name does
 * not contain "e2e", so it cannot delete a development database.
 */

use App\Models\Event;
use App\Models\Issue;
use App\Models\Project;
use App\Support\InstanceSetup;
use Illuminate\Contracts\Console\Kernel;
use Illuminate\Support\Facades\Artisan;
use Illuminate\Support\Facades\DB;

require __DIR__.'/../../vendor/autoload.php';

if (getenv('RUSTYBAR_E2E') !== '1') {
    fwrite(STDERR, "Set RUSTYBAR_E2E=1 to use the first-run database. This script deletes every table.\n");
    exit(1);
}

$app = require __DIR__.'/../../bootstrap/app.php';
$app->make(Kernel::class)->bootstrap();

$connection = DB::getDefaultConnection();

/**
 * Stops the script unless the connection uses an e2e database. It reads the
 * database that Laravel really uses, so a DB_URL or a cached config cannot
 * send `migrate:fresh` to a development database.
 */
$guard = function (): string {
    $database = (string) DB::connection()->getDatabaseName();

    if (! str_contains(basename($database), 'e2e')) {
        fwrite(STDERR, "The first-run script stopped: the database \"{$database}\" is not an e2e database. Its name must contain \"e2e\". Run `php artisan config:clear` and remove DB_URL from .env.\n");
        exit(1);
    }

    return $database;
};

$database = $guard();

$command = $argv[1] ?? '';

if ($command === 'fresh') {
    $state = __DIR__.'/.state';
    @mkdir($state, 0755, true);

    if (DB::connection()->getDriverName() === 'sqlite') {
        touch($database);
    } else {
        // CI makes only the main e2e database. Make this one on the server.
        config(["database.connections.{$connection}.database" => 'postgres']);
        DB::purge($connection);

        if (DB::selectOne('select 1 from pg_database where datname = ?', [$database]) === null) {
            DB::statement('create database "'.str_replace('"', '""', $database).'"');
        }

        config(["database.connections.{$connection}.database" => $database]);
        DB::purge($connection);
        $guard();
    }

    Artisan::call('migrate:fresh', ['--force' => true]);

    if (file_put_contents($state.'/first-run.json', json_encode(['setup_url' => InstanceSetup::url()], JSON_THROW_ON_ERROR)."\n") === false) {
        fwrite(STDERR, "The first-run script cannot write {$state}/first-run.json.\n");
        exit(1);
    }

    fwrite(STDOUT, "Made the first-run database.\n");
    exit(0);
}

if ($command === 'event' && ctype_digit($argv[2] ?? '')) {
    $project = Project::query()->find((int) $argv[2]);

    if ($project === null) {
        fwrite(STDERR, "The project {$argv[2]} does not exist.\n");
        exit(1);
    }

    $issue = Issue::factory()->for($project)->create(['first_seen' => now(), 'last_seen' => now()]);
    Event::factory()->for($issue)->create(['project_id' => $project->id]);
    fwrite(STDOUT, "Wrote the first event of project {$project->id}.\n");
    exit(0);
}

fwrite(STDERR, "Usage: php tests/e2e/first-run.php fresh | event <project id>\n");
exit(1);
