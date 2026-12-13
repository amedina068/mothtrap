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
    '_shell-abc.js': { file: 'assets/shell-abc.js', name: 'shell' },
};

const limits = { entry: 100, chunk: 20, css: 10, shell: 30 };

function check(sizes) {
    return checkBundle(manifest, (file) => sizes[file], limits);
}

describe('checkBundle', () => {
    it('passes when every file is within its budget', () => {
        const { rows, failures } = check({
            'assets/app.js': 100,
            'assets/Login.js': 5,
            'assets/app.css': 9,
            'assets/shell-abc.js': 4,
        });

        expect(rows.map((row) => row.kind)).toEqual([
            'entry',
            'css',
            'chunk',
            'shell',
        ]);
        expect(failures).toEqual([]);
    });

    it('fails when the entry grows past its budget', () => {
        const { failures } = check({
            'assets/app.js': 100.1,
            'assets/Login.js': 5,
            'assets/app.css': 9,
            'assets/shell-abc.js': 4,
        });

        expect(failures.map((row) => row.file)).toEqual(['assets/app.js']);
    });

    it('fails when one lazy chunk grows past the chunk budget', () => {
        const { failures } = check({
            'assets/app.js': 50,
            'assets/Login.js': 21,
            'assets/app.css': 9,
            'assets/shell-abc.js': 4,
        });

        expect(failures.map((row) => row.file)).toEqual(['assets/Login.js']);
    });

    it('gives the shell chunk its own budget', () => {
        const { rows, failures } = check({
            'assets/app.js': 50,
            'assets/Login.js': 5,
            'assets/app.css': 9,
            'assets/shell-abc.js': 25,
        });

        expect(
            rows.find((row) => row.file === 'assets/shell-abc.js'),
        ).toMatchObject({ kind: 'shell', budget: 30 });
        expect(failures).toEqual([]);

        const over = check({
            'assets/app.js': 50,
            'assets/Login.js': 5,
            'assets/app.css': 9,
            'assets/shell-abc.js': 30.1,
        });
        expect(over.failures.map((row) => row.file)).toEqual([
            'assets/shell-abc.js',
        ]);
    });
});
