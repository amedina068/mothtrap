<?php

namespace App\Mcp\Admin\Tools;

use App\Mcp\Admin\AdminTool;
use App\Support\Instance\InstanceDoctor;
use App\Support\ServerTokens;
use Illuminate\Contracts\JsonSchema\JsonSchema;
use Laravel\Mcp\Request;
use Laravel\Mcp\Response;
use Laravel\Mcp\Server\Attributes\Description;
use Laravel\Mcp\Server\Attributes\Name;
use Laravel\Mcp\Server\Attributes\Title;
use Laravel\Mcp\Server\Tools\Annotations\IsDestructive;
use Laravel\Mcp\Server\Tools\Annotations\IsIdempotent;
use Laravel\Mcp\Server\Tools\Annotations\IsOpenWorld;
use Laravel\Mcp\Server\Tools\Annotations\IsReadOnly;

#[Name('run-doctor')]
#[Title('Run doctor')]
#[Description('Runs the health checks of php artisan rustybar:doctor: the app key, the database, the migrations, the ingest schema marker, the storage, the Rust ingest, the spool, the queue and scheduler heartbeats, the alert dispatcher, the cache, the mail, the owner, APP_ENV, APP_DEBUG and SQLite on PHP older than 8.4. Each check has an id, a status (ok, warn or fail), a message and a fix. The output masks each token. This tool runs no fix. To run the safe fixes, run php artisan rustybar:doctor --fix on the server.')]
#[IsReadOnly]
#[IsDestructive(false)]
#[IsIdempotent]
#[IsOpenWorld(false)]
class RunDoctorTool extends AdminTool
{
    public function handle(Request $request, InstanceDoctor $doctor): Response
    {
        return $this->audited($request, function () use ($doctor): Response {
            $checks = $doctor->run(fix: false);

            // A check can show a URL or an error that holds a token.
            foreach ($checks as $index => $check) {
                $checks[$index]['message'] = ServerTokens::maskIn($check['message']);
                $checks[$index]['fix'] = ServerTokens::maskIn($check['fix']);
            }

            return self::ok(['checks' => $checks, 'summary' => InstanceDoctor::summary($checks)]);
        });
    }

    /**
     * @return array<string, mixed>
     */
    public function schema(JsonSchema $schema): array
    {
        return [];
    }
}
