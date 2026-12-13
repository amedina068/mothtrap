import { describe, expect, it } from 'vitest';

import { cn, toUrl } from '@/lib/utils';

describe('cn', () => {
    it('keeps the last of two conflicting Tailwind classes', () => {
        expect(cn('px-2 text-sm', 'px-4')).toBe('text-sm px-4');
    });

    it('drops false, null and undefined values', () => {
        expect(cn('a', false, null, undefined, { b: true, c: false })).toBe(
            'a b',
        );
    });
});

describe('toUrl', () => {
    it('returns a string href as it is', () => {
        expect(toUrl('/projects')).toBe('/projects');
    });

    it('returns the url of a Wayfinder route object', () => {
        expect(toUrl({ url: '/projects/1/issues', method: 'get' })).toBe(
            '/projects/1/issues',
        );
    });
});
