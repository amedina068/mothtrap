import { describe, expect, it } from 'vitest';

import { keyPhrase } from '@/lib/key-names';

describe('keyPhrase', () => {
    it('does not double the word key', () => {
        expect(keyPhrase('Server key')).toBe('server key');
        expect(keyPhrase('Browser key')).toBe('browser key');
    });

    it('keeps the name that a person gave', () => {
        expect(keyPhrase('Web')).toBe('key Web');
        expect(keyPhrase('iOS key')).toBe('key iOS key');
    });
});
