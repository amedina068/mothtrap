import { RoleSelect } from '@/components/members/RoleSelect';
import { Badge } from '@/components/ui/badge';
import { Button } from '@/components/ui/button';
import { canEditRole, isLastOwner, roleLabel } from '@/lib/members';
import type { MemberRow } from '@/types/members';

type MemberListProps = {
    members: MemberRow[];
    currentUserId: number;
    /** The roles that the user can give. */
    roles: string[];
    canManage: boolean;
    canManageOwners: boolean;
    onChangeRole: (member: MemberRow, role: string, done: () => void) => void;
    onRemove: (member: MemberRow) => void;
};

/**
 * The members of the organization. An owner or an admin changes a role and
 * removes a member. Only an owner changes an owner. The server sends the
 * emails to an owner or an admin only. The last owner keeps the role, so
 * the list shows no control for that owner.
 */
export function MemberList({
    members,
    currentUserId,
    roles,
    canManage,
    canManageOwners,
    onChangeRole,
    onRemove,
}: MemberListProps) {
    return (
        <ul aria-label="Members" className="divide-y divide-border">
            {members.map((member) => {
                const lastOwner = isLastOwner(member, members);
                const editable =
                    canManage &&
                    !lastOwner &&
                    canEditRole(member.role, canManageOwners);

                return (
                    <li
                        key={member.id}
                        className="flex flex-col gap-4 py-4 sm:flex-row sm:items-end sm:justify-between"
                    >
                        <div className="flex min-w-0 flex-col gap-1">
                            <p className="font-medium break-words text-foreground">
                                {member.name}
                                {member.id === currentUserId && (
                                    <span className="font-normal text-muted-foreground">
                                        {' '}
                                        (you)
                                    </span>
                                )}
                            </p>
                            {member.email && (
                                <p className="break-all text-muted-foreground sm:text-sm">
                                    {member.email}
                                </p>
                            )}
                            {canManage && lastOwner && (
                                <p className="text-muted-foreground sm:text-sm">
                                    The organization must keep at least one
                                    owner.
                                </p>
                            )}
                        </div>
                        {editable ? (
                            // Each row repeats the same control, so the
                            // "Role" label is for screen readers only.
                            <div className="flex shrink-0 items-center gap-2 [&_label]:sr-only">
                                <RoleSelect
                                    member={member}
                                    roles={roles}
                                    onChange={(role, done) =>
                                        onChangeRole(member, role, done)
                                    }
                                />
                                <Button
                                    variant="ghost"
                                    className="text-destructive"
                                    onClick={() => onRemove(member)}
                                >
                                    Remove{' '}
                                    <span className="sr-only">
                                        {member.name}
                                    </span>
                                </Button>
                            </div>
                        ) : (
                            <Badge
                                variant="secondary"
                                className="self-start sm:self-center"
                            >
                                {roleLabel(member.role)}
                            </Badge>
                        )}
                    </li>
                );
            })}
        </ul>
    );
}
