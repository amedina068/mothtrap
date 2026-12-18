import { describe, expect, it } from 'vitest';

import { looksLikeShortId } from '@/lib/short-id';

describe('looksLikeShortId', () => {
    it('accepts a prefix, a dash and the digits of an issue id', () => {
        for (const text of ['MOTH-48213', 'moth-7', 'SHOP-12', 'A1-3']) {
            expect(looksLikeShortId(text)).toBe(true);
        }
    });

    it('refuses other text', () => {
        for (const text of [
            '',
            '48213',
            'MOTH',
            'MOTH-',
            'MOTH-12abc',
            'M-12',
            'deadlock in MOTH-12',
            '1AB-12',
        ]) {
            expect(looksLikeShortId(text)).toBe(false);
        }
    });
});
