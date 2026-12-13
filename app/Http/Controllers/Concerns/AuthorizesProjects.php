<?php

namespace App\Http\Controllers\Concerns;

use App\Models\Issue;
use App\Models\Project;
use App\Models\User;
use Illuminate\Database\Eloquent\ModelNotFoundException;
use Illuminate\Http\Request;
use Illuminate\Support\Facades\Gate;

/**
 * The one view-or-404 check of the web pages, the REST API, the MCP tools
 * and ChangeIssueStateRequest. A project or an issue of another
 * organization answers the same 404 as a record that does not exist, so
 * the answer never shows that the record exists. A member without the role
 * for an action gets 403.
 */
trait AuthorizesProjects
{
    protected function ensureCanView(Request $request, Project|Issue $record): void
    {
        if (! self::canView($request->user(), $record)) {
            throw (new ModelNotFoundException)->setModel($record::class, [$record->getKey()]);
        }
    }

    protected function ensureCan(Request $request, string $ability, Project $project): void
    {
        $this->ensureCanView($request, $project);

        Gate::forUser($request->user())->authorize($ability, $project);
    }

    protected static function canView(?User $user, Project|Issue $record): bool
    {
        return $user !== null && Gate::forUser($user)->allows('view', $record);
    }
}
