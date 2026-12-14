<?php

namespace App\Console\Commands;

use App\Console\Commands\Concerns\WritesJsonOutput;
use App\Support\Instance\ApiTokens;
use Illuminate\Console\Command;

/**
 * Revokes one API token. An id that no token has exits 2 with
 * `token_not_found`, as the other commands do for a missing record. A script
 * can then tell a mistyped id from a revoke.
 */
class TokenRevokeCommand extends Command
{
    use WritesJsonOutput;

    protected $signature = 'rustybar:token:revoke
        {id : The id of the token, from rustybar:token:list}
        {--json : Write one JSON object to stdout}';

    protected $description = 'Revoke one API token';

    public function handle(): int
    {
        $id = (string) $this->argument('id');

        if (! ctype_digit($id)) {
            return $this->failWith(self::EXIT_BAD_INPUT, 'invalid_id', "The token id \"{$id}\" is not a number.", 'Run php artisan rustybar:token:list to find the id.');
        }

        if (! ApiTokens::revoke((int) $id)) {
            return $this->failWith(self::EXIT_BAD_INPUT, 'token_not_found', "No token has the id {$id}. Nothing changed.", 'Run php artisan rustybar:token:list to find the id.');
        }

        $this->note("Revoked the token {$id}.");

        return $this->respond(self::EXIT_OK, ['id' => (int) $id, 'status' => 'revoked']);
    }
}
