<?php

namespace App\Actions\Issues;

use App\Models\Project;
use App\Models\User;
use Illuminate\Validation\ValidationException;

/**
 * Finds the assignee of an issue among the members of the organization of
 * the project. A user who does not exist and a user of another
 * organization get the same error, so the error does not show which users
 * exist.
 */
class ResolveAssignee
{
    public const NOT_A_MEMBER = 'The assignee must be a member of the organization of the project.';

    public function handle(Project $project, int $userId): User
    {
        return User::query()
            ->whereKey($userId)
            ->whereHas('organizations', fn ($organizations) => $organizations->whereKey($project->organization_id))
            ->first()
            ?? throw ValidationException::withMessages(['assignee_id' => self::NOT_A_MEMBER]);
    }
}
