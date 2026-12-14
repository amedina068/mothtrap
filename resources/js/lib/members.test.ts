import { describe, expect, it } from 'vitest';

import { assignableRoles, canEditRole, isLastOwner } from '@/lib/members';
import type { MemberRow } from '@/types/members';

const ROLES = ['owner', 'admin', 'member'];

function member(id: number, role: string): MemberRow {
    return { id, name: `User ${id}`, role, joined_at: null };
}

describe('canEditRole', () => {
    it.each([
        ['owner', true, true],
        ['owner', false, false],
        ['admin', true, true],
        ['admin', false, true],
        ['member', true, true],
        ['member', false, true],
    ])(
        'a %s row, with manageOwners %s, is editable: %s',
        (role, canManageOwners, editable) => {
            expect(canEditRole(role, canManageOwners)).toBe(editable);
        },
    );
});

describe('assignableRoles', () => {
    it('gives the owner role only to a user who manages owners', () => {
        expect(assignableRoles(ROLES, true)).toEqual(ROLES);
        expect(assignableRoles(ROLES, false)).toEqual(['admin', 'member']);
    });
});

describe('isLastOwner', () => {
    it('is true only for the one owner of the list', () => {
        const owner = member(1, 'owner');
        const admin = member(2, 'admin');

        expect(isLastOwner(owner, [owner, admin])).toBe(true);
        expect(isLastOwner(admin, [owner, admin])).toBe(false);
        expect(isLastOwner(owner, [owner, member(3, 'owner')])).toBe(false);
    });
});
