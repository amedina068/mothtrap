import { describe, expect, it } from 'vitest';

import { shortRelease } from '@/lib/release';

describe('shortRelease', () => {
    it('shows 7 characters of a commit', () => {
        expect(shortRelease('9f2c1ab47de05b3c8a61f0d2e7b94c5a13d8e6f0')).toBe(
            '9f2c1ab',
        );
    });

    it('keeps each other release', () => {
        expect(shortRelease('shop@2.4.1')).toBe('shop@2.4.1');
        expect(shortRelease('2026.12.1')).toBe('2026.12.1');
        expect(shortRelease('9f2c1ab')).toBe('9f2c1ab');
        expect(shortRelease('x'.repeat(40))).toBe('x'.repeat(40));
    });
});
