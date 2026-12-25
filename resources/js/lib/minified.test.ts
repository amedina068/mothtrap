import { describe, expect, it } from 'vitest';

import { isMinified, uploadCommand } from '@/lib/minified';
import type { Frame } from '@/types/issues';

function frame(overrides: Partial<Frame> = {}): Frame {
    return {
        filename: 'https://shop.example.com/assets/app-9b8c7d.js',
        abs_path: null,
        module: null,
        function: 'submitOrder',
        lineno: 1,
        colno: 10423,
        in_app: true,
        pre_context: [],
        context_line: null,
        post_context: [],
        vars: null,
        source_url: null,
        source_ref: null,
        ...overrides,
    };
}

describe('isMinified', () => {
    it('finds the frame of a build', () => {
        expect(isMinified(frame())).toBe(true);
        expect(
            isMinified(
                frame({
                    filename: 'https://shop.example.com/a/app-3f9c2a1b.js?v=2',
                    colno: 48,
                }),
            ),
        ).toBe(true);
        expect(
            isMinified(frame({ filename: '/js/app.min.js', colno: 3 })),
        ).toBe(true);
    });

    it('does not name a mapped frame, a source file or a frame with code', () => {
        expect(
            isMinified(
                frame({
                    filename: 'src/checkout.js',
                    abs_path: 'https://shop.example.com/a/app-3f9c2a1b.js',
                    lineno: 3,
                    colno: 9,
                }),
            ),
        ).toBe(false);
        expect(isMinified(frame({ filename: 'src/Checkout.vue' }))).toBe(false);
        expect(isMinified(frame({ filename: 'app/Cart.php' }))).toBe(false);
        expect(isMinified(frame({ context_line: 'throw error;' }))).toBe(false);
        expect(isMinified(frame({ lineno: null, colno: null }))).toBe(false);
    });
});

describe('uploadCommand', () => {
    it('has the release of the event and the folder of the file', () => {
        expect(uploadCommand(frame(), 'shop@2.4.1', 3)).toBe(
            'mothtrap sourcemaps upload public/build/assets --release "shop@2.4.1" --url-prefix "~/assets/" --project 3',
        );
        expect(uploadCommand(frame(), '@acme/shop@1.0.0+build~5', 3)).toContain(
            '--release "@acme/shop@1.0.0+build~5" ',
        );
        expect(
            uploadCommand(frame({ filename: '/app.min.js' }), 'a1', 3),
        ).toContain('--url-prefix "~/" ');
    });

    it('shows a placeholder when the event has no release', () => {
        expect(uploadCommand(frame(), null, 3)).toContain(
            '--release "YOUR_RELEASE" ',
        );
    });

    // A person pastes the command in sh, in PowerShell or in cmd, and the
    // values come from an event that anyone can send.
    it.each([
        "a'; New-Item pwned #",
        'a\u2019; New-Item pwned #',
        'a\u2018b',
        'a"; id; "',
        'a\u201d; id; \u201c',
        '$(id)',
        '${HOME}',
        '`id`',
        'a & calc',
        'a | id',
        'a; id',
        'a\nid',
        'a\rid',
        'a\u0000',
        '\u001b[2K',
        'a\u202eb',
        'a\u2066b',
        'a\u200bb',
        '%PATH%',
        'a!b',
        'a\\b',
        '<release>',
        'a b',
        '--url-prefix',
        '-rf',
        '../../etc',
        'a..b',
        'caf\u00e9',
        'a'.repeat(201),
        '',
    ])('does not put the value %j in the command', (value) => {
        expect(uploadCommand(frame(), value, 3)).toBe(
            'mothtrap sourcemaps upload public/build/assets --release "YOUR_RELEASE" --url-prefix "~/assets/" --project 3',
        );

        // A folder can start with `-`, because the prefix starts with `~/`.
        if (value === '' || value.startsWith('-')) {
            return;
        }

        // `?` and `#` end the path. The part before them is the folder.
        expect(
            uploadCommand(
                frame({ filename: `https://x.example/${value}/app.min.js` }),
                'a1',
                3,
            ),
        ).toMatch(
            /^mothtrap sourcemaps upload public\/build\/assets --release "a1" --url-prefix "~\/(YOUR_FOLDER\/)?" --project 3$/,
        );
    });
});
