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

    it('gives the shared shell chunk its own budget', () => {
        const withShell = {
            ...manifest,
            '_AppLayout.js': { file: 'assets/AppLayout-a1B2c3.js' },
        };
        const sizes = {
            'assets/app.js': 50,
            'assets/Login.js': 5,
            'assets/app.css': 9,
            'assets/AppLayout-a1B2c3.js': 25,
        };

        const within = checkBundle(withShell, (file) => sizes[file], {
            ...limits,
            shell: 30,
        });
        const over = checkBundle(withShell, (file) => sizes[file], {
            ...limits,
            shell: 24,
        });

        expect(
            within.rows.find((row) => row.file === 'assets/AppLayout-a1B2c3.js')
                ?.kind,
        ).toBe('shell');
        expect(within.failures).toEqual([]);
        expect(over.failures.map((row) => row.file)).toEqual([
            'assets/AppLayout-a1B2c3.js',
        ]);
    });
});
