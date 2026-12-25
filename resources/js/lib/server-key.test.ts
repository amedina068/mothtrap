import { describe, expect, it } from 'vitest';

import { flashedServerKey } from '@/lib/server-key';

const token = { id: 3, project_id: 1, name: 'Server key', value: 'mts_1' };

describe('flashedServerKey', () => {
    it('gives the new key of the project', () => {
        expect(flashedServerKey({ server_token: token }, 1)).toBe(token);
    });

    it('ignores the key of another project, and a page with no key', () => {
        expect(flashedServerKey({ server_token: token }, 2)).toBeNull();
        expect(flashedServerKey({}, 1)).toBeNull();
        expect(flashedServerKey(undefined, 1)).toBeNull();
    });
});
