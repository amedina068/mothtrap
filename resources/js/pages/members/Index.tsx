import { Head, usePage } from '@inertiajs/react';
import { useRef, useState } from 'react';

import { MemberList } from '@/components/members/MemberList';
import { RemoveMemberDialog } from '@/components/members/RemoveMemberDialog';
import { useMutation } from '@/hooks/use-mutation';
import AppLayout from '@/layouts/AppLayout';
import { assignableRoles } from '@/lib/members';
import {
    destroy as removeMember,
    update as updateMember,
} from '@/routes/members';
import type { InvitationRow, MemberRow } from '@/types/members';

type IndexProps = {
    members: MemberRow[];
    /** Empty for a user who cannot manage the members. */
    invitations: InvitationRow[];
    roles: string[];
    can: { manage: boolean; manageOwners: boolean };
};

/**
 * The mutations keep the page state. Without it, Inertia mounts the page
 * again after each visit, and the remove dialog cannot give the focus to
 * the h1 of the page.
 */
export default function Index({ members, roles, can }: IndexProps) {
    const currentUserId = usePage().props.auth.user.id;
    const { run, processing } = useMutation();
    const [removing, setRemoving] = useState<MemberRow | null>(null);
    const [confirmOpen, setConfirmOpen] = useState(false);
    const heading = useRef<HTMLHeadingElement>(null);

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

    function askRemove(member: MemberRow): void {
        setRemoving(member);
        setConfirmOpen(true);
    }

    function remove(): void {
        if (removing === null) {
            return;
        }

        run('remove', removeMember(removing.id), {
            preserveState: true,
            onSuccess: () => setConfirmOpen(false),
        });
    }

    return (
        <AppLayout>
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
                        Public sign-up is off. A person joins with an invitation
                        link from an admin.
                    </p>
                    {!can.manage && (
                        <p className="text-muted-foreground sm:text-sm">
                            Only an owner or an admin can change the members.
                        </p>
                    )}
                </header>

                <section className="flex flex-col gap-2">
                    <p className="text-muted-foreground tabular-nums sm:text-sm">
                        {members.length === 1
                            ? '1 person'
                            : `${members.length} people`}
                    </p>
                    <MemberList
                        members={members}
                        currentUserId={currentUserId}
                        roles={assignableRoles(roles, can.manageOwners)}
                        canManage={can.manage}
                        canManageOwners={can.manageOwners}
                        onChangeRole={changeRole}
                        onRemove={askRemove}
                    />
                </section>
            </div>

            {can.manage && (
                <RemoveMemberDialog
                    memberName={removing?.name ?? ''}
                    self={removing?.id === currentUserId}
                    open={confirmOpen}
                    onOpenChange={setConfirmOpen}
                    onConfirm={remove}
                    processing={processing('remove')}
                    fallbackFocus={heading}
                />
            )}
        </AppLayout>
    );
}
