import { describe, expect, it } from 'vitest';

import { eventCount, formatBytes, formatCount } from '@/lib/format';

describe('eventCount', () => {
    it.each([
        [0, '0 events'],
        [1, '1 event'],
        [1240, '1,240 events'],
    ])('shows %d as %s', (value, text) => {
        expect(eventCount(value)).toBe(text);
    });
});

describe('formatCount', () => {
    it.each([
        [1240, '1,240'],
        [9999, '9,999'],
        [10000, '10K'],
        [12400, '12.4K'],
        [1240000, '1.2M'],
    ])('shows %d as %s', (value, text) => {
        expect(formatCount(value)).toBe(text);
    });
});

describe('formatBytes', () => {
    it.each([
        [1023, '1023 B'],
        [1024, '1.0 KB'],
        [1048576, '1.00 MB'],
    ])('shows %d as %s', (value, text) => {
        expect(formatBytes(value)).toBe(text);
    });
});
