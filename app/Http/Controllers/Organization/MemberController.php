<?php

namespace App\Http\Controllers\Organization;

use App\Actions\Organizations\InviteMember;
use App\Http\Controllers\Controller;
use App\Models\Organization;
use App\Models\OrganizationInvitation;
use App\Models\User;
use App\Support\CurrentOrganization;
use App\Support\IssueDetail;
use Illuminate\Http\RedirectResponse;
use Illuminate\Http\Request;
use Illuminate\Support\Facades\DB;
use Illuminate\Support\Facades\Gate;
use Illuminate\Validation\Rule;
use Illuminate\Validation\ValidationException;
use Inertia\Inertia;
use Inertia\Response;

/**
 * The members of the organization and the open invitations. Public sign-up
 * is off, so an admin invites a person with a link. rustybar sends no
 * email: the admin copies the link and sends it.
 */
class MemberController extends Controller
{
    public const ROLES = [Organization::ROLE_OWNER, Organization::ROLE_ADMIN, Organization::ROLE_MEMBER];

    public function index(Request $request): Response
    {
        $organization = CurrentOrganization::orFail($request->user());
        // Only an owner or an admin sees the emails and the open invitations.
        $manage = Gate::allows('manageMembers', $organization);

        return Inertia::render('members/Index', [
            'members' => $organization->users()->orderBy('name')->get()->map(fn (User $user): array => [
                'id' => $user->id,
                'name' => $user->name,
                ...($manage ? ['email' => $user->email] : []),
                'role' => $user->getRelationValue('pivot')->getAttribute('role'),
                'joined_at' => IssueDetail::time($user->getRelationValue('pivot')->created_at),
            ])->all(),
            'invitations' => ! $manage ? [] : OrganizationInvitation::query()
                ->where('organization_id', $organization->id)
                ->whereNull('accepted_at')
                ->with('invitedBy:id,name')
                ->orderByDesc('id')
                ->get()
                ->map(fn (OrganizationInvitation $invitation): array => [
                    'id' => $invitation->id,
                    'email' => $invitation->email,
                    'role' => $invitation->role,
                    'expires_at' => IssueDetail::time($invitation->expires_at),
                    'expired' => $invitation->expires_at->isPast(),
                    'invited_by' => $invitation->invitedBy?->name,
                ])->all(),
            'roles' => self::ROLES,
            'can' => [
                'manage' => $manage,
                'manageOwners' => Gate::allows('manageOwners', $organization),
            ],
        ]);
    }

    /**
     * Makes an invitation and shows its link one time. A new invitation for
     * the same email replaces the open one.
     */
    public function invite(Request $request, InviteMember $invite): RedirectResponse
    {
        $organization = CurrentOrganization::orFail($request->user());
        Gate::authorize('manageMembers', $organization);

        $input = $request->validate([
            'email' => ['required', 'string', 'email', 'max:255'],
            'role' => ['required', Rule::in(self::ROLES)],
        ]);

        if ($input['role'] === Organization::ROLE_OWNER) {
            Gate::authorize('manageOwners', $organization);
        }

        $invitation = $invite->handle($organization, $input['email'], $input['role'], $request->user());

        Inertia::flash('invitation', [
            'email' => $invitation['invitation']->email,
            'url' => $invitation['url'],
            'expires_at' => IssueDetail::time($invitation['invitation']->expires_at),
        ]);

        return back();
    }

    public function revokeInvitation(Request $request, OrganizationInvitation $invitation): RedirectResponse
    {
        $organization = CurrentOrganization::orFail($request->user());
        abort_unless($invitation->organization_id === $organization->id, 404);
        Gate::authorize('manageMembers', $organization);

        $invitation->delete();

        Inertia::flash('toast', ['type' => 'success', 'message' => 'Invitation revoked. The link does not work now.']);

        return back();
    }

    public function updateRole(Request $request, User $member): RedirectResponse
    {
        $organization = CurrentOrganization::orFail($request->user());
        Gate::authorize('manageMembers', $organization);

        $input = $request->validate(['role' => ['required', Rule::in(self::ROLES)]]);
        $current = $member->roleIn($organization);
        abort_if($current === null, 404);

        if ($current === Organization::ROLE_OWNER || $input['role'] === Organization::ROLE_OWNER) {
            Gate::authorize('manageOwners', $organization);
        }

        if ($current === Organization::ROLE_OWNER && $input['role'] !== Organization::ROLE_OWNER) {
            $this->ensureAnotherOwner($organization, $member);
        }

        $organization->users()->updateExistingPivot($member->id, ['role' => $input['role']]);

        Inertia::flash('toast', ['type' => 'success', 'message' => "{$member->name} is now {$input['role']}."]);

        return back();
    }

    public function remove(Request $request, User $member): RedirectResponse
    {
        $organization = CurrentOrganization::orFail($request->user());
        Gate::authorize('manageMembers', $organization);

        $current = $member->roleIn($organization);
        abort_if($current === null, 404);

        if ($current === Organization::ROLE_OWNER) {
            Gate::authorize('manageOwners', $organization);
            $this->ensureAnotherOwner($organization, $member);
        }

        DB::transaction(function () use ($organization, $member): void {
            $organization->users()->detach($member->id);

            // The member keeps no assigned issues in this organization.
            DB::table('issues')
                ->where('assigned_user_id', $member->id)
                ->whereIn('project_id', $organization->projects()->select('id'))
                ->update(['assigned_user_id' => null]);
        });

        Inertia::flash('toast', ['type' => 'success', 'message' => "{$member->name} was removed."]);

        return $member->is($request->user()) ? redirect()->route('home') : back();
    }

    /**
     * An organization always keeps one owner.
     */
    private function ensureAnotherOwner(Organization $organization, User $member): void
    {
        $owners = $organization->users()->wherePivot('role', Organization::ROLE_OWNER)->where('users.id', '!=', $member->id)->count();

        if ($owners === 0) {
            throw ValidationException::withMessages(['role' => 'The organization must keep at least one owner.']);
        }
    }
}
