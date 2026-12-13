import { describe, expect, it } from 'vitest';

import { checkBundle } from './bundle-size.mjs';

const manifest = {
    'resources/js/app.tsx': { file: 'assets/app.js', isEntry: true },
    'resources/js/pages/auth/Login.tsx': {
        file: 'assets/Login.js',
        isDynamicEntry: true,
    },
    'resources/css/app.css': { file: 'assets/app.css', isEntry: true },
    _font: { file: 'assets/font.woff2' },
};

const limits = { entry: 100, chunk: 20, css: 10 };

function check(sizes) {
    return checkBundle(manifest, (file) => sizes[file], limits);
}

describe('checkBundle', () => {
    it('passes when every file is within its budget', () => {
        const { rows, failures } = check({
            'assets/app.js': 100,
            'assets/Login.js': 5,
            'assets/app.css': 9,
        });

        expect(rows.map((row) => row.kind)).toEqual(['entry', 'css', 'chunk']);
        expect(failures).toEqual([]);
    });

    it('fails when the entry grows past its budget', () => {
        const { failures } = check({
            'assets/app.js': 100.1,
            'assets/Login.js': 5,
            'assets/app.css': 9,
        });

        expect(failures.map((row) => row.file)).toEqual(['assets/app.js']);
    });

    it('fails when one lazy chunk grows past the chunk budget', () => {
        const { failures } = check({
            'assets/app.js': 50,
            'assets/Login.js': 21,
            'assets/app.css': 9,
        });

        expect(failures.map((row) => row.file)).toEqual(['assets/Login.js']);
    });
});
