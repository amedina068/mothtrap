/** The label of each organization role. */
export const ROLE_LABELS: Record<string, string> = {
    owner: 'Owner',
    admin: 'Admin',
    member: 'Member',
};

export function roleLabel(role: string): string {
    return ROLE_LABELS[role] ?? role;
}

/** The roles that the user can give. Only an owner can give the owner role. */
export function assignableRoles(
    roles: string[],
    canManageOwners: boolean,
): string[] {
    return roles.filter((role) => role !== 'owner' || canManageOwners);
}
