import { Head, usePage } from '@inertiajs/react';
import { useRef } from 'react';

import { InvitationList } from '@/components/members/InvitationList';
import { InviteForm } from '@/components/members/InviteForm';
import { MemberList } from '@/components/members/MemberList';
import { OrganizationNameForm } from '@/components/members/OrganizationNameForm';
import { RemoveMemberDialog } from '@/components/members/RemoveMemberDialog';
import { RevokeInvitationDialog } from '@/components/members/RevokeInvitationDialog';
import { TeamList } from '@/components/members/TeamList';
import { useConfirmRemoval } from '@/hooks/use-confirm-removal';
import { useMutation } from '@/hooks/use-mutation';
import AppLayout from '@/layouts/AppLayout';
import { assignableRoles } from '@/lib/members';
import {
    index as membersIndex,
    destroy as removeMember,
    update as updateMember,
} from '@/routes/members';
import { destroy as revokeInvitation } from '@/routes/members/invitations';
import type { InvitationRow, MemberRow } from '@/types/members';
import type { TeamRow } from '@/types/teams';

type IndexProps = {
    members: MemberRow[];
    /** Empty for a user who cannot manage the members. */
    invitations: InvitationRow[];
    /** Empty for a user who cannot manage the members. */
    teams: TeamRow[];
    roles: string[];
    can: { manage: boolean; manageOwners: boolean };
};

/**
 * The mutations keep the page state. Without it, Inertia mounts the page
 * again after each visit, and the remove and revoke dialogs cannot give
 * the focus to the h1 of the page.
 */
export default function Index({
    members,
    invitations,
    teams,
    roles,
    can,
}: IndexProps) {
    const { auth, workspace } = usePage().props;
    const currentUserId = auth.user.id;
    const { run } = useMutation();
    const heading = useRef<HTMLHeadingElement>(null);
    const removal = useConfirmRemoval((member: MemberRow) =>
        removeMember(member.id),
    );
    const revocation = useConfirmRemoval((invitation: InvitationRow) =>
        revokeInvitation(invitation.id),
    );
    const assignable = assignableRoles(roles, can.manageOwners);

    function changeRole(member: MemberRow, role: string, done: () => void) {
        const sent = run(`role-${member.id}`, updateMember(member.id), {
            data: { role },
            preserveState: true,
            onFinish: done,
        });

        if (!sent) {
            done();
        }
    }

    return (
        <AppLayout breadcrumbs={[{ title: 'Members', href: membersIndex() }]}>
            <Head title="Members" />

            <div className="flex flex-col gap-8">
                <header className="flex flex-col gap-1">
                    <h1
                        ref={heading}
                        tabIndex={-1}
                        className="text-xl font-semibold text-foreground"
                    >
                        Members
                    </h1>
                    <p className="text-muted-foreground sm:text-sm">
                        Invite people with a link.
                    </p>
                    {!can.manage && (
                        <p className="text-muted-foreground sm:text-sm">
                            Only an owner or an admin can change the members.
                        </p>
                    )}
                </header>

                {can.manage && (
                    <InviteForm roles={assignable} focusAfterDone={heading} />
                )}

                <section className="flex flex-col gap-2">
                    <p className="text-muted-foreground tabular-nums sm:text-sm">
                        {members.length === 1
                            ? '1 person'
                            : `${members.length} people`}
                    </p>
                    <MemberList
                        members={members}
                        currentUserId={currentUserId}
                        roles={assignable}
                        canManage={can.manage}
                        canManageOwners={can.manageOwners}
                        onChangeRole={changeRole}
                        onRemove={removal.ask}
                    />
                </section>

                {can.manage && (
                    <InvitationList
                        invitations={invitations}
                        onRevoke={revocation.ask}
                    />
                )}

                {can.manage && (
                    <TeamList
                        teams={teams}
                        members={members}
                        fallbackFocus={heading}
                    />
                )}

                {can.manageOwners && workspace && (
                    <OrganizationNameForm name={workspace.organization.name} />
                )}
            </div>

            {can.manage && (
                <>
                    <RemoveMemberDialog
                        memberName={removal.target?.name ?? ''}
                        self={removal.target?.id === currentUserId}
                        {...removal.dialog}
                        fallbackFocus={heading}
                    />
                    <RevokeInvitationDialog
                        email={revocation.target?.email ?? ''}
                        {...revocation.dialog}
                        fallbackFocus={heading}
                    />
                </>
            )}
        </AppLayout>
    );
}
