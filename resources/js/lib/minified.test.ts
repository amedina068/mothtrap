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
            "mothtrap sourcemaps upload public/build/assets --release 'shop@2.4.1' --url-prefix '~/assets/' --project 3",
        );
    });

    it('takes the commit when the event has no release', () => {
        expect(uploadCommand(frame(), null, 3)).toContain(
            '--release "$(git rev-parse HEAD)"',
        );
    });

    it('quotes the text of an event, because a person pastes the command', () => {
        const command = uploadCommand(
            frame({ filename: "https://x.example/a'$(id)/app.min.js" }),
            "1'; id; '$(id)",
            3,
        );

        expect(command).toContain(
            `--release '1'\\''; id; '\\''$(id)' --url-prefix '~/a'\\''$(id)/'`,
        );
        // A line break or an escape code can run or hide a command in a terminal.
        expect(uploadCommand(frame(), 'a\nid', 3)).toContain(
            '--release "$(git rev-parse HEAD)"',
        );
        expect(uploadCommand(frame(), '\u001b[2K', 3)).not.toContain('\u001b');
    });
});
