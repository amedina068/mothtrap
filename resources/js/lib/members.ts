import type { MemberRow } from '@/types/members';

/** The label of each organization role. */
export const ROLE_LABELS: Record<string, string> = {
    owner: 'Owner',
    admin: 'Admin',
    member: 'Member',
};

export function roleLabel(role: string): string {
    return ROLE_LABELS[role] ?? role;
}

/**
 * True when a user who can manage members can change this role, or give
 * it. Only an owner changes an owner or gives the owner role.
 */
export function canEditRole(role: string, canManageOwners: boolean): boolean {
    return role !== 'owner' || canManageOwners;
}

/** The roles that the user can give. */
export function assignableRoles(
    roles: string[],
    canManageOwners: boolean,
): string[] {
    return roles.filter((role) => canEditRole(role, canManageOwners));
}

/**
 * True for the one owner of the organization. The server refuses to
 * remove the last owner or to give that owner another role.
 */
export function isLastOwner(member: MemberRow, members: MemberRow[]): boolean {
    return (
        member.role === 'owner' &&
        members.filter((row) => row.role === 'owner').length === 1
    );
}
