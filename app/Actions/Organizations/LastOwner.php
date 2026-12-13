<?php

namespace App\Actions\Organizations;

use App\Models\Organization;
use App\Models\User;

/**
 * The rule that an organization always keeps one owner.
 *
 * The members page uses this rule before it removes an owner or changes the
 * role of an owner. The account delete uses it before it deletes a user.
 */
class LastOwner
{
    /**
     * True when the organization has an owner other than the user.
     */
    public function hasAnotherOwner(Organization $organization, User $user): bool
    {
        return $organization->users()
            ->wherePivot('role', Organization::ROLE_OWNER)
            ->where('users.id', '!=', $user->id)
            ->exists();
    }

    /**
     * The first organization (by name) where the user is the only owner, or
     * null when each organization of the user keeps another owner.
     */
    public function organizationOnlyOwnedBy(User $user): ?Organization
    {
        return $user->organizations()
            ->wherePivot('role', Organization::ROLE_OWNER)
            ->orderBy('organizations.name')
            ->get()
            ->first(fn (Organization $organization): bool => ! $this->hasAnotherOwner($organization, $user));
    }
}
