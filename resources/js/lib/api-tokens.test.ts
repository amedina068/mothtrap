import { describe, expect, it } from 'vitest';

import { ABILITY_HELP, expiryLabel } from '@/lib/api-tokens';

describe('expiryLabel', () => {
    it.each([
        ['7d', '7 days'],
        ['90d', '90 days'],
        ['365d', '1 year'],
        ['never', 'No expiry'],
    ])('labels %s as %s', (expiry, label) => {
        expect(expiryLabel(expiry)).toBe(label);
    });
});

describe('ABILITY_HELP', () => {
    it('explains each product ability', () => {
        expect(Object.keys(ABILITY_HELP)).toEqual([
            'issues:read',
            'issues:write',
            'issues:delete',
            'projects:read',
            'projects:write',
            'releases:read',
            'releases:write',
        ]);
    });
});
