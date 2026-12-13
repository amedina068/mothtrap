<?php

namespace App\Actions\Organizations;

use App\Models\Organization;
use App\Models\User;
use Closure;
use Illuminate\Support\Facades\DB;
use Illuminate\Validation\ValidationException;

/**
 * The rule that an organization always keeps one owner, and that the
 * instance always keeps one instance owner.
 *
 * The members page uses this rule before it removes an owner or changes the
 * role of an owner. The account delete uses it before it deletes a user.
 *
 * The check and the change run in one transaction. The transaction locks
 * the organization rows first, in the order of their id. On Postgres, two
 * requests that change the owners of one organization thus run one after
 * the other, and the second request reads the result of the first. SQLite
 * has no row locks, but it lets only one transaction write at a time.
 */
class LastOwner
{
    /**
     * Runs $change if the organization keeps an owner after it. Use it to
     * remove a member or to give a member a role that is not owner.
     *
     * @throws ValidationException on `role` when $member is the last owner
     */
    public function changeMember(Organization $organization, User $member, Closure $change): void
    {
        DB::transaction(function () use ($organization, $member, $change): void {
            $this->lockOrganizations([$organization->id]);

            if ($member->roleIn($organization) === Organization::ROLE_OWNER && ! $this->hasAnotherOwner($organization, $member)) {
                throw ValidationException::withMessages(['role' => 'The organization must keep at least one owner.']);
            }

            $change();
        });
    }

    /**
     * Runs $change, which deletes the account of $user, if each organization
     * of the user and the instance keep an owner after it.
     *
     * @throws ValidationException on `password` when $user is the last owner
     */
    public function deleteAccount(User $user, Closure $change): void
    {
        DB::transaction(function () use ($user, $change): void {
            $this->lockOrganizations($user->organizations()->pluck('organizations.id')->map(fn (mixed $id): int => (int) $id)->all());
            $instanceOwners = User::query()->where('is_owner', true)->orderBy('id')->lockForUpdate()->pluck('id');

            $message = $this->organizationMessage($user);

            if ($message === null && $instanceOwners->all() === [$user->id]) {
                $message = 'You are the only owner of this rustybar instance. Make another user an instance owner first.';
            }

            if ($message !== null) {
                throw ValidationException::withMessages(['password' => $message]);
            }

            $change();
        });
    }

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
     * The error for the first organization (by name) where the user is the
     * only owner, or null when each organization keeps another owner.
     */
    private function organizationMessage(User $user): ?string
    {
        $organization = $user->organizations()
            ->wherePivot('role', Organization::ROLE_OWNER)
            ->orderBy('organizations.name')
            ->get()
            ->first(fn (Organization $organization): bool => ! $this->hasAnotherOwner($organization, $user));

        if ($organization === null) {
            return null;
        }

        return $organization->users()->count() === 1
            ? "You are the only member of {$organization->name}. Invite a member and make them an owner first."
            : "You are the last owner of {$organization->name}. Make another member an owner first.";
    }

    /**
     * Locks the organization rows in the order of their id, so two
     * transactions cannot lock them in a different order.
     *
     * @param  array<int, int>  $ids
     */
    private function lockOrganizations(array $ids): void
    {
        if ($ids === []) {
            return;
        }

        Organization::query()->whereKey($ids)->orderBy('id')->lockForUpdate()->pluck('id');
    }
}
